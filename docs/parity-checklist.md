# Rust 与原版功能等价清单

基线：rust 8766dc3a（2026-12-31）。M0–M7 基础候选已完成，60 项离线自动测试与多类实际 GPUI 合成资源回归通过。清单描述实现范围，不以里程碑或测试数冒充真实客户端功能覆盖率。

| 优先级 | 原版入口或模块 | 已实现 | 仍待迁移 / 验收 |
| --- | --- | --- | --- |
| P0 | CASC 初始化与 DB2 | 本地/CDN 资源读取、Listfile 自动加载、TACT 自动加载与手动覆盖、目录 DBD 自动发现与缓存、手动 DBD 导入 | Data 页通用 DBD 自动识别（manifest）、真实在线元数据与游戏数据验收（遵守合法授权与原始数据边界） |
| P0 | 资源浏览 | GPUI 双栏/窄窗切换，原版图标导航、资源分类、搜索交集、原始名称/FDID、目录与清单、批量导出 | 各分类专用页面完整布局、文件树和更细粒度过滤 |
| P0 | Character / Creature / ItemSet | 角色、NPC、物品、套装、装饰 DB2 目录，基础 geoset 自定义及 NPC 装备几何 | 装备附件和 collection model，完整皮肤/材质组合，条件自定义、头盔种族/性别规则及 NPC 外观 |
| P1 | Zones | WDT/ADT 地块、地形及场景基础 | Area/UiMap 区域地图、相位、拼接预览与导出 |
| P1 | Blender | OBJ、glTF、GLB、STL 和放置 CSV 等输出 | Blender addon 安装/检测/导入工作流，真实 Blender 和 UE 场景验证 |
| P1 | Audio / Video / Fonts / Text | 签名识别、系统默认查看器、RAW 与有限文字预览 | 应用内音视频播放、VP9 AVI 处理、字体渲染/预览及专用文本浏览（仅操作合法用户资源） |
| P1 | M2 / WMO | 静态带纹理预览、分组、M2/SKEL 基础动画和导出 | 完整材质、透明混合/GPU Shader、更多动画插值、WMO doodad set 与附属模型 |
| P1 | 地图 / 地形 | WDT/ADT、穴洞、共享高度图、基础纹理、OBJ、CSV、液体 JSON | OBJ1/LOD、WMO 集合、原版复杂地形材质、地图和场景渲染 |
| P2 | 纹理 / Legacy | 主流 BLP2、旧 MPQ/M2/WMO、MDX/M3 基础 | BLP1（含旧版 JPEG/调色板）、旧版完整材质动画和 alpha WMO |
| P2 | DB2/DBC/DBD | WDBC、WDC2–5 常见固定记录，WDC3–5 部分 sparse、typed CSV | WDC2 sparse、更多压缩和加密 sparse，以及不同真实表/版本核对 |
| P2 | 设置、更新与发行 | 简中/英文、部分持久偏好、自适应布局、Windows 本地 ZIP 及 CI | 真实视觉审阅、完整原版设置、帮助、更新机制、许可证审查和签名发行 |

优先顺序：先补自动初始化和资源分类，再补角色/NPC 装备和外观等价；地图、旧格式、Blender 集成逐步推进。每个切片更新此清单与 roadmap，按 AGENTS.md 验证后提交，不用原始游戏资产作为仓库测试数据。

最终验收须使用用户合法提供的真实客户端及对应 Blender/UE，核对资源名称/文件内容、几何层级、坐标、材质、地图连续性、动画与性能；尚未执行，不宣称完成。

### 自动 DBD（目录与角色/NPC）

- 目录、角色自定义和 NPC 装备使用与游戏版本或 DB2 layout 匹配的 WoWDBDefs。先读取用户选择的目录（或安装目录 definitions），再读取独立缓存，缺失时后台请求原版项目配置的公开元数据源；最大 4 MiB，安全表名、取消请求、验证后原子写入缓存。
- 无需首次手工选择目录；保留资源设置中的本地 DBD 目录选项，以及目录的更换操作。Data 页选中 DB2/DBC 时自动匹配 DBD（含 manifest FDID 与 canonical 表名映射）；保留手工导入和原始预览/CSV 回退。原版 manifest 表名列表与名称搜索已恢复；真实行表格、分页和当前页选择复制已迁移；行筛选及当前页选中 CSV 文件已迁移；选中及整表 MySQL/MariaDB INSERT SQL 导出已迁移；跨页选择及原版可选 DDL 待迁移。
- 62 项离线测试通过，Clippy 无警告；模拟下载与缓存匹配已测试，未验证真实在线服务与游戏数据。

- 本机 GPUI 合成 NPC、角色、ItemSet 与 HouseDecor 四项验收通过，均取消显式设置 DBD 目录，仍完成模型预览、筛选与导出。

- Data 页自动匹配：manifest 最大 8 MiB，验证表名与 ID、三日缓存与离线回退；63 项测试、Clippy、CASC HouseDecor 表自动匹配并导出 CSV（ID;Name_lang;ModelFileDataID），MPQ 手工 DBD/原始/typed/sparse CSV 验收均通过。实际网络与游戏数据未验收。

- 原版 Data 专用目录：manifest 规范表名与当前资源 ID 交集，按名称排序，未映射的 DB2/DBC 名称回退；不依赖 Listfile，原始列表不受影响。宽窗左侧约 23%，保留窄窗切换。64 项测试、Clippy、GPUI 无 Listfile 的 HouseDecor manifest 搜索/自动解析/CSV 验收通过。

- Data 表格：真实 DBD 字段列、DB2/DBC 32 行有界页、水平滚动、交替行色、点击选择并复制含标题 CSV；翻页重置页内选择，完整 CSV 导出仍可用。65 项测试、Clippy、GPUI HouseDecor 实际字段和选择回归通过；未做像素级比对。

- Data 独立行筛选：所有真实列值不区分大小写匹配，后台分页（32 行），按当前页选择导出 CSV，原本整表 CSV 保留；写入原子且默认不覆盖。65 项测试、Clippy、GPUI CHAIR 筛选及选中/完整 CSV 内容一致。跨页选择、原版正则及可选 DDL 待迁移。

- Data SQL：支持当前页选中行复制和原子导出，以及整表流式 INSERT（每 100 行一批）；按 DBD 类型保留数字与文本，反引号标识符、单引号和反斜线/控制字符安全转义。拒绝非法数字；不自动包含 DROP/CREATE，不执行任何数据库语句。66 项测试、Clippy、实际 GPUI HouseDecor 选中与整表 SQL 文件一致（仅合成数据）。

- CASC/远端初始化：原版 TACT 公共元数据源、本地授权密钥文件、旧版 keyring 与独立三日缓存；4 MiB 上限、结构验证、取消及旧缓存回退。手动路径可持久、恢复自动，不在日志或偏好中保存密钥内容。67 项测试、Clippy、本机合成 BLTE 加密资源在无手动导入前提下成功读取；未测试在线源或实际游戏数据。

- 原版 Textures 专用页已复刻：棋盘透明背景、自然比例预览、通道切换、mip、原格式显示和导出菜单。68 项测试、Clippy 与 GPUI 合成纹理 smoke 通过（RAW/PNG/WebP、重试和覆盖）。Atlas 区域预览/裁切与真实截图验收尚待完成。

- Atlas Regions：按原版 DB2 字段映射，原始尺寸校验、边界/总像素限制、按实际预览比例叠加；全分辨率 RGBA 裁切 PNG/WebP，按成员 ID 和安全名称导出，复用原子写入及默认不覆盖。69 项测试通过（另 1 项在线测试忽略）、Clippy、GPUI 合成双 DB2 图集裁切逐像素检查及普通纹理回归通过；真实数据和截图未验收。

- Text：原版专用预览、等宽文本、UTF-8 完整分页与复制、单个或已选中 RAW 导出已实现，70 项测试通过（另 1 在线测试忽略），Clippy 与 GPUI 合成 16400 字节 UTF-8 文本分页和原始字节导出验收通过。复制来源单测验证，未改真实桌面剪贴板；上限 1 MiB，超限原始导出。
