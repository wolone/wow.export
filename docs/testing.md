# 测试与验收

## 测试层级

1. 单元：所有二进制解析器测试有效、截断、溢出、非法长度、未知 chunk、版本差异；不可信输入不得导致 panic。
2. 集成：合成 archive → ResourceSource → parser → exporter → 读取输出；验证缓存复用、失败重试、取消、文件覆写。
3. 对照：同 build/locale/文件/配置在旧 wow.export 与 Rust 运行，记录输入哈希、旧/新输出目录和工具版本；比较语义。
4. GUI：真实 Windows 测试启动/退出、中文输入、DPI 125%/150%、目录选择、搜索过滤、键盘、取消、错误提示、3D resize/设备丢失后恢复。
5. 独立导入：使用 Blender 和目标 UE 版本（验收时记录具体版本），测试 OBJ/glTF/GLB、纹理、动画、地形、摆放与液体。UE 不应成为核心单元测试依赖。

## 矩阵

| 类别 | 正常用例 | 边界 / 失败 |
| --- | --- | --- |
| CASC/CDN/BLTE | 同源原始 SHA-256 一致、本地/远端一致 | 缺档、校验失败、无网络、缺 TACT key、局部读取、取消 |
| MPQ | 多 archive 覆盖和名称索引 | 压缩变体、错误路径、旧版本差异 |
| DB2/DBC | 字段、record、locale、关系/数组 | 未知版本、非法偏移、空数据 |
| BLP/纹理 | 尺寸/alpha/mip/像素基准 | 截断/DXT 容量、异常尺寸 |
| M2/WMO | mesh/material/skin/bones/group/doodad set | 缺失子文件、多个 skin、损坏动画 |
| ADT/WDT | 单 tile、相邻 tile、WMO/M2、共享高度范围 | 洞、液体、跨区坐标、平坦高度、多对象、取消 |
| Writer | 读取有效 OBJ/glTF/CSV/PNG/JSON | 路径逃逸、重复、覆写关闭、磁盘不足、文件锁 |
| GUI | 源选择与导出闭环 | 快速切换 build、旧任务回传、并发取消、窗口关闭 |

对于浮点坐标、法线、动画使用绝对+相对容差（每个 fixture 固定具体容差并注明单位）；比较顶点/三角形数量、拓扑、索引范围、材质引用、骨骼层级/关键帧。纹理优先比较解码像素；高度图检查相邻边界、共享 min/max、位深。严禁只比较文件是否存在。

## 测试数据与安全

将小型可再分发的合成 fixtures 存在 tests/fixtures 内，每个包含来源、许可证、构造方法、预期结果；实际游戏文件使用用户合法本地安装，放在仓库外通过测试变量传入。默认 CI 不依赖在线 CDN、不包含游戏资产、任何受保护的音乐录制或凭据。网络实测为显式 opt-in；记录 build/locale 与结果，不把缺网当作通过。

可在 M2 后增加 fuzz/property tests，重点检查 chunk 长度、解压上限、路径和数值转换；发现崩溃必须添加回归 fixture。禁止对真实原始资源做 destructive 修改。

## 性能记录

测同一电脑、build/locale、数据集、分辨率及缓存状态；每项至少三次，记录冷/热缓存中位数、P95（样本足够时）、峰值内存、CPU/GPU、I/O 和结果正确性。

| 基准 | 量测 |
| --- | --- |
| 启动到可用 | 时间、RSS |
| 枚举/搜索列表 | 首次加载、查询延迟、UI 帧 |
| BLP/M2/WMO 解码 | MB/s、峰值内存 |
| 单 ADT 与 4x4 tile 地图导出 | 总耗时、峰值内存、输出量 |
| 连续预览 | 帧耗时、显存、resize/关闭后回收 |
| 导出取消 | 从点击到停止的延迟、残留文件 |

M1-M2 实测旧版基准后设定目标，不虚构提升百分比；新旧差异须同时报告正确性和资源占用。发布门槛：关键功能无已知数据丢失、冻结/崩溃或高优先级兼容回归；所有适用检查通过，无法测试的平台明确标注。

### M6 合成 MPQ GUI 验收

在项目目录运行 cargo run -p wow-export-storage --example smoke_mpq_fixture --offline --locked -- target/smoke-mpq-new （目录须不存在），创建完全合成的 base/patch 两份 MPQ 与本地 DBD。cargo build -p wow-export-app --offline --locked 后创建空输出目录 target/smoke-mpq-new-output，运行 target/debug/wow-export-app.exe --smoke-mpq target/smoke-mpq-new target/smoke-mpq-new-output；预期 MPQ SMOKE PASS、BUILD SMOKE PASS，输出 asset.txt、data.csv、typed.csv、install.csv。验证命名查找、覆盖优先级、文本、原始与 typed DBC CSV、安装清单，不含真实游戏资产。

- M6 MPQ smoke fixture 扩展为 8 个命名资源，验证 WotLK MD20/SKIN 和 V17 MOTX WMO 的纹理引用与命名组分辨，另有 Vanilla/TBC 内嵌 view 核心测试。新增输出 file_4.obj、file_4.mtl、texture_6.png、file_7.glb；同一 smoke 命令通过。
