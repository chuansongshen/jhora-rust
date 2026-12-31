# JHora 8 原版对照样本

数据摘自 Windows 版 Jagannatha Hora 8.0.0.0 的复制表格，保留原版显示精度。运行 `cargo test --release -p jhora-core --test extended_algorithms` 可重放专项测试。

配置 B 取自 `cases/第三轮/B/jhora.ini`，D 取自 `cases/待验收/默认/jhora.ini`。编号对应仓库中的同名出生资料。case40 位于 `待验收/盲测`，使用 D。时间均为当地时间。

| 文件 | 读取方式 |
| --- | --- |
| `case*-Chara.txt` | B 组 D1。每行是主运星座、起日、年数，后接已展开的 Parasara 和 K.N. Rao 子运顺序，每个星座占两个字母。年数由起止日期差除以 365.24 后取整。三张样本的首轮主运相同，后十二行仅用于 Parasara。两派首轮年数不同的案例另见测试中的 case83、87、93。 |
| `21-Sat-Ket.txt`、`96-Jup-Moon.txt`、`mid-Jup-Sun.txt` | 每行是三级运主星、起止时刻。21 用 D，96 和 mid 用 B。mid 使用 case21 的北京坐标和日期，时间改为 07:19:00，用于检查跨午夜舍入。 |
| `case*-Aspects.txt` | D1 对 D1。首列为受照对象，其后为日、月、火、水、木、金、土、罗、计施照百分比。跳过自身，其他 `-` 视为零。21、40 用 D，96 用 B。 |
| `Combust.txt` | 每行是配置、日期、时间和火、水、木、金、土的燃烧标记。全部使用 case21 的北京坐标、UTC+8 和零海拔。日距 5.996° 与 6.004° 的样本限定了 6° 附近的变化，恰好等于 6° 的结果尚未直接观测。 |

落宫、七次换座时刻和七张战争表的期望值写在 `extended_algorithms.rs` 中。战争表的胜、负两列相互独立，不能从汇总表唯一推断所有配对或同度破平规则。
