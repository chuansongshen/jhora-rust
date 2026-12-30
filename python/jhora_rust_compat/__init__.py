"""零侵入 Python 兼容适配层：将 swisseph 与 PyJHora 全部转发至 Rust 底座。"""

from __future__ import annotations

import enum
import importlib.abc
import json
import sys
import types
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Mapping, Sequence


REPO_ROOT = Path(__file__).resolve().parents[3]


def _load_native_bridge():
    here = Path(__file__).resolve().parent
    if str(here) not in sys.path:
        sys.path.insert(0, str(here))
    import jhora_py_bridge  # type: ignore

    return jhora_py_bridge


class _BlockedOriginFinder(importlib.abc.MetaPathFinder):
    """在隔离验证模式下禁止导入原版 swisseph 或 jhora，确保 100% 走 Rust 底座。"""

    def __init__(self, blocked_roots: set[str]) -> None:
        self._blocked_roots = blocked_roots

    def find_spec(self, fullname: str, path: Any, target: Any = None):
        root = fullname.split(".", 1)[0]
        if root in self._blocked_roots:
            raise ImportError(f"隔离模式已禁用原版第三方依赖: {fullname}")
        return None


class Place:
    """兼容 drik.Place：支持 4 元组解包，同时保留 elevation 属性。"""

    def __init__(
        self,
        name: str,
        latitude: float,
        longitude: float,
        timezone: float,
        elevation: float = 0.0,
    ) -> None:
        self.name = str(name)
        self.latitude = float(latitude)
        self.longitude = float(longitude)
        self.timezone = float(timezone)
        self.elevation = float(elevation)

    def __iter__(self):
        yield self.name
        yield self.latitude
        yield self.longitude
        yield self.timezone

    def __repr__(self) -> str:
        return (
            f"Place(Place={self.name!r}, latitude={self.latitude}, "
            f"longitude={self.longitude}, timezone={self.timezone}, "
            f"elevation={self.elevation})"
        )


@dataclass(frozen=True)
class Date:
    year: int
    month: int
    day: int

    def __iter__(self):
        yield self.year
        yield self.month
        yield self.day


class DHASA_YEAR_DURATION(enum.Enum):
    MEAN_SIDEREAL_YEAR = 1
    TRUE_SIDEREAL_YEAR = 2
    MEAN_TROPICAL_YEAR = 3
    TRUE_TROPICAL_YEAR = 4
    SAVANA_YEAR = 5
    MEAN_LUNAR_YEAR = 6
    TRUE_LUNAR_YEAR = 7
    GREGORIAN_YEAR = 8


class MAHA_DHASA_DEPTH(enum.Enum):
    MAHA_DHASA_ONLY = 1
    ANTARA = 2
    PRATYANTARA = 3
    SOOKSHMA = 4
    PRANA = 5
    DEHA = 6


class DRIG_TYPE:
    PVR_PAPER = 1
    PVR_BOOK = 2


def _enum_int(value: Any, default: int = 3) -> int:
    if value is None:
        return default
    return int(getattr(value, "value", value))


def _place_args(place: Any) -> tuple[float, float, float, float]:
    return (
        float(place.latitude),
        float(place.longitude),
        float(place.timezone),
        float(getattr(place, "elevation", 0.0)),
    )


def _norm_positions(positions: Sequence[Any]) -> list[tuple[Any, tuple[int, float]]]:
    out = []
    for item in positions:
        body, (sign, deg) = item[0], item[1]
        out.append((body, (int(sign), float(deg))))
    return out


def build_swisseph_module(bridge: Any) -> types.ModuleType:
    mod = types.ModuleType("swisseph")
    mod.version = bridge.swe_version()
    mod.set_ephe_path = bridge.swe_set_ephe_path
    mod.set_topo = bridge.swe_set_topo
    mod.set_sid_mode = bridge.swe_set_sid_mode
    mod.set_delta_t_userdef = bridge.swe_set_delta_t_userdef
    mod.close = bridge.swe_close
    mod.calc = bridge.swe_calc
    mod.calc_ut = bridge.swe_calc_ut
    mod.fixstar = bridge.swe_fixstar
    mod.fixstar_ut = bridge.swe_fixstar_ut
    mod.get_ayanamsa_ex = bridge.swe_get_ayanamsa_ex
    mod.get_ayanamsa_ex_ut = bridge.swe_get_ayanamsa_ex_ut
    mod.get_ayanamsa_ut = bridge.swe_get_ayanamsa_ut
    mod.get_ayanamsa = bridge.swe_get_ayanamsa
    mod.deltat = bridge.swe_deltat
    mod.deltat_ex = bridge.swe_deltat_ex
    mod.julday = bridge.swe_julday
    mod.revjul = bridge.swe_revjul
    mod.cotrans = bridge.swe_cotrans
    mod.azalt = bridge.swe_azalt
    mod.day_of_week = bridge.swe_day_of_week
    mod.sidtime = bridge.swe_sidtime
    mod.solcross_ut = bridge.swe_solcross_ut
    mod.degnorm = lambda x: float(x) % 360.0

    def houses_ex(
        tjd_ut: float,
        lat: float,
        lon: float,
        hsys: bytes | str = b"P",
        flags: int = 0,
    ):
        if isinstance(hsys, str):
            hsys_byte = hsys.encode("ascii")[0]
        elif isinstance(hsys, (bytes, bytearray)):
            hsys_byte = hsys[0]
        else:
            hsys_byte = int(hsys)
        cusps, angles = bridge.swe_houses_ex(tjd_ut, lat, lon, hsys_byte, flags)
        return tuple(cusps), tuple(angles)

    def rise_trans(
        tjd_ut: float,
        ipl: int,
        rsmi: int = 0,
        geopos: tuple[float, float, float] = (0.0, 0.0, 0.0),
        atpress: float = 0.0,
        attemp: float = 0.0,
        flags: int = bridge.FLG_SWIEPH,
        starname: str | None = None,
    ):
        ret, tret = bridge.swe_rise_trans(
            tjd_ut, ipl, rsmi, tuple(geopos), atpress, attemp, flags, starname
        )
        return ret, tuple(tret)

    mod.houses_ex = houses_ex
    mod.houses = lambda tjd_ut, lat, lon, hsys=b"P": houses_ex(tjd_ut, lat, lon, hsys, 0)
    mod.rise_trans = rise_trans

    for name in dir(bridge):
        if name.isupper():
            setattr(mod, name, getattr(bridge, name))

    return mod


def build_jhora_modules(bridge: Any) -> dict[str, types.ModuleType]:
    """构造与 PyJHora 调用面兼容的模块化树，所有计算转由 Rust vedic-primitives 执行。"""
    # 1. jhora.const
    const_mod = types.ModuleType("jhora.const")
    const_mod._ephe_path = str(REPO_ROOT / "ephe")
    const_mod._ascendant_symbol = "L"
    const_mod._pp_count_upto_ketu = 10
    const_mod._EXALTED_UCCHAM = 4
    const_mod._FRIEND = 3
    const_mod._DEBILITATED_NEECHAM = 0
    const_mod._NEUTRAL_SAMAM = 2
    const_mod.SUN_ID = 0
    const_mod.MOON_ID = 1
    const_mod.MARS_ID = 2
    const_mod.MERCURY_ID = 3
    const_mod.JUPITER_ID = 4
    const_mod.VENUS_ID = 5
    const_mod.SATURN_ID = 6
    const_mod.RAHU_ID = 7
    const_mod.KETU_ID = 8
    const_mod._MARS = 4
    const_mod._MERCURY = 2
    const_mod._JUPITER = 5
    const_mod._VENUS = 3
    const_mod._SATURN = 6
    const_mod.SUN_TO_SATURN = [0, 1, 2, 3, 4, 5, 6]
    const_mod.SUN_TO_KETU = [0, 1, 2, 3, 4, 5, 6, 7, 8]
    const_mod.ARIES = 0
    const_mod.TAURUS = 1
    const_mod.GEMINI = 2
    const_mod.CANCER = 3
    const_mod.LEO = 4
    const_mod.VIRGO = 5
    const_mod.LIBRA = 6
    const_mod.SCORPIO = 7
    const_mod.SAGITTARIUS = 8
    const_mod.CAPRICORN = 9
    const_mod.AQUARIUS = 10
    const_mod.PISCES = 11
    const_mod.odd_signs = [0, 2, 4, 6, 8, 10]
    const_mod.even_signs = [1, 3, 5, 7, 9, 11]
    const_mod.fixed_signs = [1, 4, 7, 10]
    const_mod.dual_signs = [2, 5, 8, 11]
    const_mod.movable_signs = [0, 3, 6, 9]
    const_mod.even_footed_signs = [3, 4, 5, 9, 10, 11]
    const_mod.house_owners = [2, 5, 3, 1, 0, 3, 5, 2, 4, 6, 6, 4]
    const_mod._house_owners_list = [2, 5, 3, 1, 0, 3, 5, 2, 4, 6, 6, 4]
    const_mod.moola_trikona_of_planets = [4, 1, 0, 5, 8, 6, 10, 5, 11]
    const_mod.planet_deep_exaltation_longitudes = [10.0, 33.0, 298.0, 165.0, 95.0, 357.0, 200.0]
    const_mod.planet_deep_debilitation_longitudes = [190.0, 213.0, 118.0, 345.0, 275.0, 177.0, 20.0]
    const_mod.planet_relations = [
        [5, 3, 3, 2, 3, 1, 1, 1, 2],
        [3, 5, 2, 3, 2, 2, 2, 2, 2],
        [3, 3, 5, 1, 3, 2, 2, 2, 2],
        [3, 1, 2, 5, 2, 3, 2, 2, 1],
        [3, 3, 3, 1, 5, 1, 2, 1, 2],
        [1, 1, 2, 3, 2, 5, 3, 3, 2],
        [1, 1, 1, 3, 2, 3, 5, 3, 1],
        [1, 1, 1, 2, 2, 3, 3, 5, 2],
        [3, 2, 3, 2, 2, 1, 1, 2, 5],
    ]
    const_mod.temporary_friend_raasi_positions = [1, 2, 3, 9, 10, 11]
    const_mod.house_strengths_of_planets = [
        [4, 1, 2, 2, 5, 2, 0, 3, 3, 1, 1, 3],
        [2, 4, 3, 5, 3, 3, 2, 0, 2, 2, 2, 2],
        [5, 2, 1, 0, 3, 1, 2, 5, 3, 4, 2, 3],
        [2, 3, 5, 1, 3, 5, 3, 2, 2, 2, 2, 0],
        [3, 1, 1, 4, 3, 3, 1, 3, 5, 0, 2, 5],
        [2, 5, 3, 1, 1, 0, 5, 2, 3, 3, 3, 4],
        [0, 3, 3, 1, 1, 3, 4, 1, 2, 5, 5, 2],
        [1, 4, 4, 1, 1, 3, 3, 0, 0, 3, 1, 3],
        [1, 0, 0, 1, 1, 3, 3, 4, 4, 3, 1, 3],
    ]
    const_mod.day_rulers = [
        [0, 1, 2, 3, 4, 5, 6, -1],
        [1, 2, 3, 4, 5, 6, -1, 0],
        [2, 3, 4, 5, 6, -1, 0, 1],
        [3, 4, 5, 6, -1, 0, 1, 2],
        [4, 5, 6, -1, 0, 1, 2, 3],
        [5, 6, -1, 0, 1, 2, 3, 4],
        [6, -1, 0, 1, 2, 3, 4, 5],
    ]
    const_mod.night_rulers = [
        [4, 5, 6, -1, 0, 1, 2, 3],
        [5, 6, -1, 0, 1, 2, 3, 4],
        [6, -1, 0, 1, 2, 3, 4, 5],
        [0, 1, 2, 3, 4, 5, 6, -1],
        [1, 2, 3, 4, 5, 6, -1, 0],
        [2, 3, 4, 5, 6, -1, 0, 1],
        [3, 4, 5, 6, -1, 0, 1, 2],
    ]
    const_mod.hora_bala_hora_order = [6, 4, 2, 0, 5, 3, 1]
    const_mod.abdahipathi_weekdays = [2, 3, 4, 5, 6, 0, 1]
    const_mod.sapthavargaja_factors = [1, 2, 3, 7, 9, 12, 30]
    const_mod.shad_bala_factors = [5, 6, 5, 7, 6.5, 5.5, 5]
    const_mod.daily_mean_motions = {
        0: 0.9855609323563241,
        1: 13.176135332820786,
        4: 0.5240193,
        2: 4.0923181,
        5: 0.0830963,
        3: 1.6021464,
        6: 0.0334393,
        11: -0.05280146039251785,
        -10: -0.05280146039251785,
    }
    const_mod.nara_rasi_longitudes = [(60, 90), (150, 180), (180, 210), (240, 255), (300, 330)]
    const_mod.jalachara_rasi_longitudes = [(90, 120), (285, 300), (330, 360)]
    const_mod.chatushpada_rasis = [(0, 30), (30, 60), (120, 150), (255, 270), (270, 285)]
    const_mod.keeta_rasis = [(210, 240)]
    const_mod.ashtakavarga_rasimana_multipliers = [7, 10, 8, 4, 10, 6, 7, 8, 9, 5, 11, 12]
    const_mod.ashtakavarga_grahamana_multipliers = [5, 5, 8, 5, 10, 7, 5]
    const_mod.ashtakavarga_rasi_owners = [4, 3, (0, 7), (2, 5), (8, 11), (1, 6), (9, 10)]
    const_mod.vimsopaka_bala_scores = [5, 7, 10, 15, 18]
    const_mod.shadvarga_amsa_vimsopaka = {1: 6, 2: 2, 3: 4, 9: 5, 12: 2, 30: 1}
    const_mod.sapthavarga_amsa_vimsopaka = {1: 5, 2: 2, 3: 3, 7: 1, 9: 2.5, 12: 4.5, 30: 2}
    const_mod.dhasavarga_amsa_vimsopaka = {
        1: 3, 2: 1.5, 3: 1.5, 7: 1.5, 9: 1.5, 10: 1.5, 12: 1.5, 16: 1.5, 30: 1.5, 60: 5,
    }
    const_mod.shodhasa_varga_amsa_vimsopaka = {
        1: 3.5, 2: 1, 3: 1, 4: 0.5, 7: 0.5, 9: 3, 10: 0.5, 12: 0.5,
        16: 2, 20: 0.5, 24: 0.5, 27: 0.5, 30: 1, 40: 0.5, 45: 0.5, 60: 4,
    }
    const_mod.vimsottari_dict = {8: 7, 5: 20, 0: 6, 1: 10, 2: 7, 7: 18, 4: 16, 6: 19, 3: 17}
    const_mod.kalachakra_dhasa_duration = [7, 16, 9, 21, 5, 9, 16, 7, 10, 4, 4, 10]
    const_mod.kalachakra_navamsa = {
        i: (
            [0, 1, 2, 3],
            [4, 5, 6, 7],
            [8, 9, 10, 11],
            [7, 6, 5, 3],
            [4, 2, 1, 0],
            [11, 10, 9, 8],
        )[i % 6]
        for i in range(27)
    }
    const_mod.narayana_dhasa_normal_progression = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        [1, 8, 3, 10, 5, 0, 7, 2, 9, 4, 11, 6],
        [2, 10, 6, 5, 1, 9, 8, 4, 0, 11, 7, 3],
        [3, 2, 1, 0, 11, 10, 9, 8, 7, 6, 5, 4],
        [4, 9, 2, 7, 0, 5, 10, 3, 8, 1, 6, 11],
        [5, 9, 1, 2, 6, 10, 11, 3, 7, 8, 0, 4],
        [6, 7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5],
        [7, 2, 9, 4, 11, 6, 1, 8, 3, 10, 5, 0],
        [8, 4, 0, 11, 7, 3, 2, 10, 6, 5, 1, 9],
        [9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 11, 10],
        [10, 3, 8, 1, 6, 11, 4, 9, 2, 7, 0, 5],
        [11, 3, 7, 8, 0, 4, 5, 9, 1, 2, 6, 10],
    ]
    const_mod.narayana_dhasa_saturn_exception_progression = [
        [(s + i) % 12 for i in range(12)] for s in range(12)
    ]
    const_mod.narayana_dhasa_ketu_exception_progression = [
        [0, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1],
        [1, 6, 11, 4, 9, 2, 7, 0, 5, 10, 3, 8],
        [2, 6, 10, 11, 3, 7, 8, 0, 4, 5, 9, 1],
        [3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2],
        [4, 11, 6, 1, 8, 3, 10, 5, 0, 7, 2, 9],
        [5, 1, 9, 8, 4, 0, 11, 7, 3, 2, 10, 6],
        [6, 5, 4, 3, 2, 1, 0, 11, 10, 9, 8, 7],
        [7, 0, 5, 10, 3, 8, 1, 6, 11, 4, 9, 2],
        [8, 0, 4, 5, 9, 1, 2, 6, 10, 11, 3, 7],
        [9, 10, 11, 0, 1, 2, 3, 4, 5, 6, 7, 8],
        [10, 5, 0, 7, 2, 9, 4, 11, 6, 1, 8, 3],
        [11, 7, 3, 2, 10, 6, 5, 1, 9, 8, 4, 0],
    ]
    const_mod.DHASA_YEAR_DURATION = DHASA_YEAR_DURATION
    const_mod.MAHA_DHASA_DEPTH = MAHA_DHASA_DEPTH
    const_mod.DRIG_TYPE = DRIG_TYPE

    # 2. jhora.utils
    utils_mod = types.ModuleType("jhora.utils")

    def julian_day_number(dob: Sequence[int], tob: Sequence[float]) -> float:
        y, m, d = int(dob[0]), int(dob[1]), int(dob[2])
        h = float(tob[0]) if len(tob) > 0 else 0.0
        mi = float(tob[1]) if len(tob) > 1 else 0.0
        s = float(tob[2]) if len(tob) > 2 else 0.0
        return bridge.vp_julian_day_number(y, m, d, h, mi, s)

    def gregorian_to_jd(date_obj: Any) -> float:
        if hasattr(date_obj, "year"):
            return bridge.vp_gregorian_to_jd(int(date_obj.year), int(date_obj.month), int(date_obj.day))
        return bridge.vp_gregorian_to_jd(int(date_obj[0]), int(date_obj[1]), int(date_obj[2]))

    def get_house_planet_list_from_planet_positions(positions: Sequence[Any]) -> list[str]:
        return list(bridge.vp_house_planet_list(_norm_positions(positions)))

    def get_planet_house_dictionary_from_planet_positions(positions: Sequence[Any]) -> dict[Any, int]:
        return {item[0]: int(item[1][0]) for item in positions}

    utils_mod.julian_day_number = julian_day_number
    utils_mod.gregorian_to_jd = gregorian_to_jd
    utils_mod.jd_to_gregorian = bridge.vp_jd_to_gregorian
    utils_mod.count_rasis = bridge.vp_count_rasis
    utils_mod.get_house_planet_list_from_planet_positions = get_house_planet_list_from_planet_positions
    utils_mod.get_planet_house_dictionary_from_planet_positions = get_planet_house_dictionary_from_planet_positions

    # 3. jhora.panchanga.drik
    drik_mod = types.ModuleType("jhora.panchanga.drik")
    drik_mod.Place = Place
    drik_mod.Date = Date
    drik_mod.utils = utils_mod
    drik_mod.PLANET_FLAGS = bridge.vp_drik_planet_flags()
    drik_mod.planet_list = dict(bridge.vp_drik_planet_list())

    def set_planet_list(
        set_rahu_ketu_as_true_nodes: bool = True,
        include_western_planets: bool = False,
    ) -> None:
        del include_western_planets
        bridge.vp_drik_set_planet_list(bool(set_rahu_ketu_as_true_nodes))
        drik_mod.planet_list = dict(bridge.vp_drik_planet_list())

    def set_ayanamsa_mode(
        ayanamsa_mode: str = "LAHIRI",
        ayanamsa_value: float | None = None,
        jd: float | None = None,
    ) -> None:
        bridge.vp_drik_set_ayanamsa_mode(str(ayanamsa_mode), ayanamsa_value, jd)

    def sunrise(jd_local: float, place: Any):
        h, hms, sr_jd = bridge.vp_drik_sunrise(float(jd_local), *_place_args(place))
        return [h, hms, sr_jd]

    def vaara(jd_local: float, place: Any) -> int:
        return int(bridge.vp_drik_vaara(float(jd_local), *_place_args(place)))

    def sree_lagna(jd_local: float, place: Any):
        return tuple(bridge.vp_drik_sree_lagna(float(jd_local), *_place_args(place)))

    def dhasa_year_duration(
        jd: float,
        place: Any,
        dhasa_duration_type: Any = DHASA_YEAR_DURATION.MEAN_TROPICAL_YEAR,
    ) -> float:
        return float(
            bridge.vp_drik_dhasa_year_duration(
                float(jd), *_place_args(place), _enum_int(dhasa_duration_type)
            )
        )

    def dhasavarga(jd: float, place: Any, divisional_chart_factor: int = 1):
        res = bridge.vp_charts_divisional_chart(
            float(jd), *_place_args(place), int(divisional_chart_factor), 1
        )
        return [[b, (s, d)] for b, (s, d) in res[1:]]

    drik_mod.set_planet_list = set_planet_list
    drik_mod.set_ayanamsa_mode = set_ayanamsa_mode
    drik_mod.sidereal_longitude = lambda jd_utc, planet: float(
        bridge.vp_drik_sidereal_longitude(float(jd_utc), int(planet))
    )
    drik_mod.sunrise = sunrise
    drik_mod.vaara = vaara
    drik_mod.sree_lagna = sree_lagna
    drik_mod.dhasa_year_duration = dhasa_year_duration
    drik_mod.dhasavarga = dhasavarga

    # 4. jhora.horoscope.chart.charts
    charts_mod = types.ModuleType("jhora.horoscope.chart.charts")

    def rasi_chart(jd: float, place: Any):
        res = bridge.vp_charts_rasi_chart(float(jd), *_place_args(place))
        return [[b, (s, d)] for b, (s, d) in res]

    def divisional_chart(
        jd: float,
        place: Any,
        divisional_chart_factor: int = 1,
        chart_method: int = 1,
    ):
        res = bridge.vp_charts_divisional_chart(
            float(jd), *_place_args(place), int(divisional_chart_factor), int(chart_method)
        )
        return [[b, (s, d)] for b, (s, d) in res]

    def divisional_positions_from_rasi_positions(
        rasi_positions: Sequence[Any],
        divisional_chart_factor: int = 1,
        chart_method: int = 1,
    ):
        bodies = [item[0] for item in rasi_positions]
        coords = [(int(item[1][0]), float(item[1][1])) for item in rasi_positions]
        res = bridge.vp_charts_divisional_positions(
            coords,
            int(divisional_chart_factor),
            int(chart_method),
        )
        return [[b, (s, d)] for b, (s, d) in zip(bodies, res)]

    charts_mod.rasi_chart = rasi_chart
    charts_mod.divisional_chart = divisional_chart
    charts_mod.divisional_positions_from_rasi_positions = divisional_positions_from_rasi_positions

    # 5. jhora.horoscope.chart.house
    house_mod = types.ModuleType("jhora.horoscope.chart.house")
    house_mod.kendras = lambda: [list(r) for r in bridge.vp_house_kendras()]
    house_mod.aspected_planets_of_the_raasi = lambda h2p, raasi: list(
        bridge.vp_house_aspected_planets(list(h2p), int(raasi))
    )
    house_mod._get_compound_relationships_of_planets = lambda h2p: [
        list(r) for r in bridge.vp_house_compound_relationships(list(h2p))
    ]
    house_mod.house_owner_from_planet_positions = (
        lambda pp, sign, check_during_dhasa=False: int(
            bridge.vp_house_owner(_norm_positions(pp), int(sign), bool(check_during_dhasa))
        )
    )
    house_mod.stronger_rasi_from_planet_positions = lambda pp, r1, r2: int(
        bridge.vp_house_stronger_rasi(_norm_positions(pp), int(r1), int(r2))
    )
    house_mod.sthira_karakas = lambda pp: list(
        bridge.vp_house_sthira_karakas(_norm_positions(pp))
    )

    # 6. jhora.horoscope.chart.ashtakavarga
    ashtaka_mod = types.ModuleType("jhora.horoscope.chart.ashtakavarga")

    def get_ashtaka_varga(houses: Sequence[str]):
        bav, sav, pav = bridge.vp_ashtakavarga(list(houses))
        return [list(r) for r in bav], list(sav), [[list(r) for r in m] for m in pav]

    ashtaka_mod.get_ashtaka_varga = get_ashtaka_varga

    # 7. jhora.horoscope.chart.strength
    strength_mod = types.ModuleType("jhora.horoscope.chart.strength")
    strength_mod.const = const_mod
    strength_mod.utils = utils_mod
    strength_mod.drik = drik_mod
    strength_mod.charts = charts_mod
    strength_mod.house = house_mod
    strength_mod.planet_mean_positions_at_epoch_ujjain_1900 = [
        257.4568, -1, 270.22, 164, 220.04, 328.51, 236.74,
    ]
    strength_mod._DAYS_FROM_EPOCH = lambda jd, place: float(
        bridge.vp_strength_days_from_epoch(float(jd), *_place_args(place))
    )
    strength_mod._sapthavargaja_bala_2 = lambda pp, factor, rel: list(
        bridge.vp_strength_sapthavargaja_single(
            _norm_positions(pp), int(factor), [list(map(int, r)) for r in rel]
        )
    )
    strength_mod._ojayugama_bala = lambda rasi_pp, d9_pp: list(
        bridge.vp_strength_ojayugama(_norm_positions(rasi_pp), _norm_positions(d9_pp))
    )
    strength_mod._kendra_bala = lambda rasi_pp: list(
        bridge.vp_strength_kendra(_norm_positions(rasi_pp))
    )
    strength_mod._tribhaga_bala = lambda jd, place: list(
        bridge.vp_strength_tribhaga(float(jd), *_place_args(place))
    )
    strength_mod._vaaradhipathi = lambda jd, place: list(
        bridge.vp_strength_vaaradhipathi(float(jd), *_place_args(place))
    )
    setattr(
        strength_mod,
        "__bhava_drik_bala_calc_1",
        lambda angle, planet: float(bridge.vp_strength_bhava_drik_curve(float(angle), int(planet))),
    )
    strength_mod._bhava_dig_bala = lambda jd, place: list(
        bridge.vp_strength_bhava_dig(float(jd), *_place_args(place))
    )
    strength_mod.bhava_drishti_bala = lambda jd, place: list(
        bridge.vp_strength_bhava_drishti(float(jd), *_place_args(place))
    )
    strength_mod.shad_bala = lambda jd, place: [
        list(r) for r in bridge.vp_strength_shad_bala(float(jd), *_place_args(place))
    ]
    strength_mod._nathonnath_bala = lambda jd, place: list(
        bridge.vp_strength_nathonnath(float(jd), *_place_args(place))
    )
    strength_mod._paksha_bala = lambda jd, place: list(
        bridge.vp_strength_paksha(float(jd), *_place_args(place))
    )
    strength_mod._hora_bala = lambda jd, place: list(
        bridge.vp_strength_hora(float(jd), *_place_args(place))
    )
    strength_mod._ayana_bala = lambda jd, place: list(
        bridge.vp_strength_ayana(float(jd), *_place_args(place))
    )
    strength_mod._yuddha_bala = lambda jd, place: list(
        bridge.vp_strength_yuddha(float(jd), *_place_args(place))
    )
    strength_mod._cheshta_bala_new = lambda jd, place, use_epoch_table=True: list(
        bridge.vp_strength_cheshta_base(
            float(jd), *_place_args(place), bool(use_epoch_table)
        )
    )

    # 8. jhora.horoscope.dhasa.graha.ashtottari
    ashtottari_mod = types.ModuleType("jhora.horoscope.dhasa.graha.ashtottari")

    def get_ashtottari_dhasa_bhukthi(
        jd: float,
        place: Any,
        dhasa_level_index: Any = MAHA_DHASA_DEPTH.ANTARA,
        dhasa_duration_type: Any = DHASA_YEAR_DURATION.MEAN_TROPICAL_YEAR,
    ):
        del dhasa_level_index
        rows = bridge.vp_dasha_ashtottari(
            float(jd), *_place_args(place), _enum_int(dhasa_duration_type)
        )
        return [[lords, start, dur] for lords, start, dur in rows]

    ashtottari_mod.get_ashtottari_dhasa_bhukthi = get_ashtottari_dhasa_bhukthi

    # 9. jhora.horoscope.dhasa.raasi.{drig, shoola, niryaana}
    drig_mod = types.ModuleType("jhora.horoscope.dhasa.raasi.drig")

    def get_drig_dhasa_antardhasa(
        jd: float,
        place: Any,
        dhasa_method: Any = DRIG_TYPE.PVR_PAPER,
        dhasa_level_index: Any = MAHA_DHASA_DEPTH.ANTARA,
        round_duration: bool = False,
        dhasa_duration_type: Any = DHASA_YEAR_DURATION.MEAN_TROPICAL_YEAR,
    ):
        del dhasa_level_index, round_duration
        rows = bridge.vp_dasha_drig(
            float(jd),
            *_place_args(place),
            int(dhasa_method),
            _enum_int(dhasa_duration_type),
        )
        return list(rows)

    drig_mod.get_dhasa_antardhasa = get_drig_dhasa_antardhasa

    shoola_mod = types.ModuleType("jhora.horoscope.dhasa.raasi.shoola")

    def get_shoola_dhasa_bhukthi(
        dob: Sequence[int],
        tob: Sequence[float],
        place: Any,
        dhasa_level_index: int = 2,
        house_index: int = 1,
        antardhasa_seed_option: int = 2,
        round_duration: bool = False,
        dhasa_duration_type: Any = DHASA_YEAR_DURATION.MEAN_TROPICAL_YEAR,
    ):
        del dhasa_level_index, antardhasa_seed_option, round_duration
        h = float(tob[0]) if len(tob) > 0 else 0.0
        mi = float(tob[1]) if len(tob) > 1 else 0.0
        s = float(tob[2]) if len(tob) > 2 else 0.0
        rows = bridge.vp_dasha_shoola(
            int(dob[0]),
            int(dob[1]),
            int(dob[2]),
            h,
            mi,
            s,
            *_place_args(place),
            int(house_index),
            _enum_int(dhasa_duration_type),
        )
        return list(rows)

    shoola_mod.get_dhasa_bhukthi = get_shoola_dhasa_bhukthi

    niryaana_mod = types.ModuleType("jhora.horoscope.dhasa.raasi.niryaana")

    def get_niryaana_dhasa_bhukthi(
        dob: Sequence[int],
        tob: Sequence[float],
        place: Any,
        dhasa_level_index: int = 2,
        round_duration: bool = False,
        dhasa_duration_type: Any = DHASA_YEAR_DURATION.MEAN_TROPICAL_YEAR,
    ):
        del dhasa_level_index, round_duration
        h = float(tob[0]) if len(tob) > 0 else 0.0
        mi = float(tob[1]) if len(tob) > 1 else 0.0
        s = float(tob[2]) if len(tob) > 2 else 0.0
        rows = bridge.vp_dasha_niryaana(
            int(dob[0]),
            int(dob[1]),
            int(dob[2]),
            h,
            mi,
            s,
            *_place_args(place),
            _enum_int(dhasa_duration_type),
        )
        return list(rows)

    niryaana_mod.get_dhasa_bhukthi = get_niryaana_dhasa_bhukthi

    # Package hierarchy wiring
    jhora_pkg = types.ModuleType("jhora")
    jhora_pkg.__path__ = []
    jhora_pkg.const = const_mod
    jhora_pkg.utils = utils_mod

    panchanga_pkg = types.ModuleType("jhora.panchanga")
    panchanga_pkg.__path__ = []
    panchanga_pkg.drik = drik_mod

    horoscope_pkg = types.ModuleType("jhora.horoscope")
    horoscope_pkg.__path__ = []

    chart_pkg = types.ModuleType("jhora.horoscope.chart")
    chart_pkg.__path__ = []
    chart_pkg.ashtakavarga = ashtaka_mod
    chart_pkg.charts = charts_mod
    chart_pkg.house = house_mod
    chart_pkg.strength = strength_mod

    dhasa_pkg = types.ModuleType("jhora.horoscope.dhasa")
    dhasa_pkg.__path__ = []

    graha_pkg = types.ModuleType("jhora.horoscope.dhasa.graha")
    graha_pkg.__path__ = []
    graha_pkg.ashtottari = ashtottari_mod

    raasi_pkg = types.ModuleType("jhora.horoscope.dhasa.raasi")
    raasi_pkg.__path__ = []
    raasi_pkg.drig = drig_mod
    raasi_pkg.shoola = shoola_mod
    raasi_pkg.niryaana = niryaana_mod

    jhora_pkg.panchanga = panchanga_pkg
    jhora_pkg.horoscope = horoscope_pkg
    horoscope_pkg.chart = chart_pkg
    horoscope_pkg.dhasa = dhasa_pkg
    dhasa_pkg.graha = graha_pkg
    dhasa_pkg.raasi = raasi_pkg

    return {
        "jhora": jhora_pkg,
        "jhora.const": const_mod,
        "jhora.utils": utils_mod,
        "jhora.panchanga": panchanga_pkg,
        "jhora.panchanga.drik": drik_mod,
        "jhora.horoscope": horoscope_pkg,
        "jhora.horoscope.chart": chart_pkg,
        "jhora.horoscope.chart.ashtakavarga": ashtaka_mod,
        "jhora.horoscope.chart.charts": charts_mod,
        "jhora.horoscope.chart.house": house_mod,
        "jhora.horoscope.chart.strength": strength_mod,
        "jhora.horoscope.dhasa": dhasa_pkg,
        "jhora.horoscope.dhasa.graha": graha_pkg,
        "jhora.horoscope.dhasa.graha.ashtottari": ashtottari_mod,
        "jhora.horoscope.dhasa.raasi": raasi_pkg,
        "jhora.horoscope.dhasa.raasi.drig": drig_mod,
        "jhora.horoscope.dhasa.raasi.shoola": shoola_mod,
        "jhora.horoscope.dhasa.raasi.niryaana": niryaana_mod,
    }


def _restore_int_keys(mapping: Any) -> Any:
    if isinstance(mapping, dict):
        return {int(k) if isinstance(k, str) and k.isdigit() else k: v for k, v in mapping.items()}
    return mapping


def _normalize_rust_chart(chart: dict[str, Any]) -> dict[str, Any]:
    """将 JSON 序列化中转为字符串的行星编号键（shadbala / vimsopaka）还原为 Python int 键。"""
    for container in (chart, chart.get("vedic"), chart.get("pyjhora")):
        if not isinstance(container, dict):
            continue
        if isinstance(container.get("shadbala"), dict):
            container["shadbala"] = _restore_int_keys(container["shadbala"])
        if isinstance(container.get("vimsopaka"), dict):
            container["vimsopaka"] = {
                scheme: _restore_int_keys(scores)
                for scheme, scores in container["vimsopaka"].items()
            }
    return chart


def generate_chart_via_rust_core(
    birth_data: Mapping[str, Any],
    config_path: Path | str | None = None,
) -> dict[str, Any]:
    """通过纯 Rust `jhora-core` 计算完整排盘，返回与 Python `generate_chart` 完全兼容的字典。"""
    bridge = _load_native_bridge()
    required_keys = ("date", "time", "timezone", "lat", "lon")
    missing = [k for k in required_keys if k not in birth_data]
    if missing:
        raise ValueError(f"Missing required birth_data key(s): {', '.join(missing)}")

    payload: dict[str, Any] = {}
    payload["date"] = str(birth_data["date"])
    payload["time"] = str(birth_data["time"])

    tz = birth_data["timezone"]
    if isinstance(tz, bool):
        raise ValueError(f"Invalid timezone value: {tz}")
    if isinstance(tz, (int, float)):
        payload["timezone"] = float(tz)
    elif isinstance(tz, str):
        payload["timezone"] = tz
    else:
        raise ValueError(f"Invalid timezone value: {tz}")

    try:
        payload["lat"] = float(birth_data["lat"])
        payload["lon"] = float(birth_data["lon"])
    except (TypeError, ValueError) as exc:
        raise ValueError("Latitude and longitude must be numeric") from exc

    if "altitude" in birth_data and birth_data["altitude"] is not None:
        try:
            payload["altitude"] = float(birth_data["altitude"])
        except (TypeError, ValueError) as exc:
            raise ValueError("Altitude must be numeric") from exc

    if birth_data.get("ayanamsa") is not None:
        try:
            payload["ayanamsa"] = float(birth_data["ayanamsa"])
        except (TypeError, ValueError) as exc:
            raise ValueError("Ayanamsa must be numeric") from exc

    for key in (
        "true_nodes",
        "include_extended_metrics",
        "strict_ephemeris",
        "jhora_compatibility",
        "jhora_profile",
    ):
        if key in birth_data and birth_data[key] is not None:
            payload[key] = birth_data[key]

    if birth_data.get("ephemeris_path") is not None:
        payload["ephemeris_path"] = str(Path(birth_data["ephemeris_path"]).expanduser())

    cfg_str: str | None
    if config_path is None:
        default_path = Path("config/jhora.ini").expanduser().resolve()
        if not default_path.is_file():
            raise FileNotFoundError(f"Configuration file not found: {default_path}")
        cfg_str = str(default_path)
    else:
        cfg_str = str(Path(config_path).expanduser().resolve())

    raw_json = bridge.core_generate_chart_json(json.dumps(payload), cfg_str)
    return _normalize_rust_chart(json.loads(raw_json))


def install_swisseph_only(*, block_original: bool = True) -> None:
    """仅替换 swisseph（M0 验证用）。"""
    bridge = _load_native_bridge()
    swe_mod = build_swisseph_module(bridge)
    if block_original:
        sys.meta_path.insert(0, _BlockedOriginFinder({"swisseph"}))
    sys.modules["swisseph"] = swe_mod


def install_all(*, block_original: bool = True) -> None:
    """完整替换 swisseph 与 PyJHora（M3 全量隔离验证用）。"""
    bridge = _load_native_bridge()
    swe_mod = build_swisseph_module(bridge)
    jhora_mods = build_jhora_modules(bridge)
    if block_original:
        sys.meta_path.insert(0, _BlockedOriginFinder({"swisseph", "jhora"}))
    sys.modules["swisseph"] = swe_mod
    sys.modules.update(jhora_mods)


def install_rust_core(*, block_original: bool = True) -> None:
    """替换 swisseph、PyJHora，并将 `jhora_replication.generate_chart` 切换至 Rust `jhora-core`（M4 全量验收用）。"""
    install_all(block_original=block_original)
    import jhora_replication
    import jhora_replication.engine as engine_mod

    engine_mod.generate_chart = generate_chart_via_rust_core  # type: ignore[assignment]
    jhora_replication.generate_chart = generate_chart_via_rust_core  # type: ignore[assignment]
