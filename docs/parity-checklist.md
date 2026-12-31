# Rust 与原版功能等价清单

**2026-12-31 复核**：M0–M7 可运行候选已完成；下表以 rust 分支 d9fc4461 及后续实际验收为基准。116 项 Rust 离线测试、1 项需公开网络的测试忽略、4 项 Blender Python 静态测试；合成 GPUI 验收按功能执行。不是按代码行估算的迁移百分比，也不等同于真实客户端像素级验收。

| 优先级 | 原版入口/模块 | 已实现并有合成验收 | 仍待迁移/验收 |
| --- | --- | --- | --- |
| P0 | CASC 初始化、Listfile、DBD | 本地/CDN、MPQ，Listfile、TACT、DBD/FDID manifest 自动读取/缓存与手动覆盖 | 实际公开在线元数据及用户的真实版本、异常与加密资源 |
| P0 | 资源浏览 | 原版布局的源选择、图标导航、Raw、Install、Data/Text/Fonts/Textures/Models/Maps/目录工作区，帮助/变更日志/设置，中英界面 | 其余原版高级设置与真实视觉对照；未知文件识别 |
| P0 | Characters/Creatures/ItemSets/Items/Decor | 真实目录关系、默认/条件身体模型、外部蒙皮集合、固定外观、皮肤合成、NPC/角色装备及原版槽位、套装成员、附着/复位和模型导出 | 真实复杂装备组合、未支持材质及视觉核对 |
| P1 | Models M2/WMO | 静态纹理 CPU 预览、现代/旧版 M2 碰撞网格、几何组、M2/SKEL/AFID 动画、WMO 附属组与布局 CSV、全局 WMO WDT、原版 WMO 小地图 | GPU 材质/透明混合、更多动画插值、真实 3D 交互性能和场景 |
| P1 | Maps | WDT/ADT 分块 RAW、MPHD 附件、OBJ0/1、LOD、嵌套 M2/WMO、DB2 GameObjects、洞/高度图/液体、遭遇标记、512 小地图与选区 PNG/JSON、Alpha Maps 分块及整图、CPU 1K/4K 和分块8K/16K | 原版完整 GPU 地形烘焙、完整超高分辨率真实性能、更多地图渲染与真实场景 |
| P1 | Zones | Area/UiMap 目录、资料片、相位图层、底图/叠加层、独立相位多选及原分辨率 PNG/WebP 批量导出 |真实客户端数据与视觉核对 |
| P1 | Data/DB2 | WDBC、WDC2–5 固定记录、WDC2/1SLC/WDC3–5 无压缩稀疏、DBD typed CSV、字段/正则筛选与跨页选择 CSV/SQL、整表 SQL、显式可选 DDL | 更多稀疏压缩/加密与不一致记录计数；真实表/版本 |
| P1 | Textures/Legacy | BLP1 JPEG/调色板、BLP2 常用压缩与透明通道、mip 与 PNG/WebP/RAW、Atlas 裁切；旧 MPQ/M2/WMO、MDX/M3 基础 | 旧版复杂材质/动画/alpha WMO、BLP0 和更多异常压缩；真实资源 |
| P1 | Blender | OBJ/GLB/glTF/STL、布局 CSV、液体、0.3.19 插件分块/整图 Alpha Maps、静态契约与可安装 ZIP | 实际 Blender 节点/渲染及 UE 导入；一键安装和完整材质支持 |
| P2 | Audio/Video/Fonts/Text | 资源签名、授权本地系统查看器、RAW；Text 分页复制、Fonts 实际字形及进程内预览 | 应用内音视频、VP9 AVI 解码、完整输入法和字体覆盖（不下载受保护音乐） |
| P2 | 发行 | Windows 本地便携 ZIP、CI、第三方依赖清单、双语持久偏好、自适应布局 | 最新候选打包验收、签名、更新机制、真实高清/窄窗视觉验收 |

**后续优先级**：剩余资源筛选与地图对象 批量导出；持续按 AGENTS.md/Ponytail 逐片测试并本地提交。CPU 渲染不是原版 WebGL 像素级替代；真实验收须使用用户合法提供的客户端与 Blender/UE，检查坐标、纹理、几何、动画、连续性与性能，不把游戏资产提交到仓库。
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

- Fonts：复刻原版 32px 字符格（20px 字形）、深灰背景、120px 预览输入，按真实 cmap 映射筛分页，包含原 Latin/Greek/Cyrillic 范围及 CJK/私用区。复用已锁定 ttf-parser 0.25.1 与 GPUI 进程本地字体注册，拒绝同名/不匹配/超预算，未安装系统字体；支持字形点击、键入/退格/粘贴和 RAW 导出。71 项测试通过（另 1 在线忽略），Clippy、合成 GPUI 开源测试字体的注册/字形/输入及逐字节导出通过。完整 IME、字体集/重名与真实截图验收仍待完善。

- Models：复刻模型/目录模型专用工作区、64px 实际纹理带、独立纹理预览与原尺寸 PNG 导出/返回、右侧已有相机/动画/分组/角色选择及底部格式菜单。71 项测试、Clippy、GPUI 合成 M2/WMO 贴图带逐像素导出及宽窄窗、OBJ/glTF/GLB/STL、NPC/角色定制回归通过。渲染仍为有界 CPU，尚未完成原 WebGL shader、透明材质、显示选项或真实截图验收。

- 模型预览显示选项已完成：有界地面网格、真实三角线框、bind 和动画关节骨骼、贴图及透明/黑色背景，保留源数据和导出；71 项测试（像素和关节位置断言）、Clippy、实际 GPUI M2/WMO/贴图带/显示开关与 AFID 动画回归通过。GPU 材质、背景颜色自定义及真实截图未验收。

- Maps 原版地图目录：按 Map DB2 Directory/MapName_lang/ExpansionID/WdtFileDataID 自动 DBD，当前资源 ID 交集、路径回退、资料片原图标、Map ID/FDID/名称筛选，未安装 WDT 排除。72 项测试通过（另 1 在线忽略）、Clippy、合成 GPUI 未命名 WDT/资料片/地图 ID/地图导出及普通 WDT 回归通过。地图缩放/地图 minimap/Zone/3D 场景继续迁移。

- Maps 交互工作区：64×64 实际 WDT 网格、缩放滚动、有效地块多选、ADT查看及保留选择返回、原版布局和现有导出格式菜单。73 项测试通过（另 1 在线忽略）、Clippy、GPUI 自动 Map DB2 和普通 WDT 两套合成选择/缩放/返回/相邻高度图接缝/OBJ/贴图/CSV/液体回归通过。地图 minimap 纹理、框选、全局 WMO 和 Zone 仍待迁移。

- Maps minimap：真实 MAID/命名路径，原转置坐标、16px 拼图与64图块批次（首批自动），后续手动加载，选中显示半透明覆盖、512px PNG 格式导出，缺失/失败状态保留。74 项测试通过（另1在线忽略）、Clippy、GPUI 合成两种路径、512px逐像素输出及普通地图回归通过。自动可见区域流式加载及高分辨率实时预览尚未完全等价。

- Zones：区域目录、资料片过滤、AreaTable/UiMapAssignment 与 UiMapXMapArt 相位关联，UiMapArt/StyleLayer/Tile 分层合成和原尺寸PNG导出已实现。75 项测试（另 1 在线忽略）、Clippy、实际 GPUI 合成两相位 Map Art 逐像素 PNG 和 Maps 回归通过；真实游戏与 WorldMapOverlay/WorldMapOverlayTile、base/overlay独立开关、批量导出仍待完成。

- Zones 叠加层：75 项工作区测试通过（1 项实时网络测试忽略）、Clippy 通过，GPUI 合成验收覆盖实际关联、偏移、alpha 混合（允许 1 个通道值的舍入误差）、独立图层开关及 PNG 导出，原底图场景回归通过。真实游戏客户端及原版视觉逐像素对比尚未验收。

- NPC 装备附着基础：MD21/SKA1 有界附着点 lookup、坐标转换、网格合并与父骨骼刚性权重已经实现。77 项测试通过（1 项实时联网测试忽略）、Clippy 通过；装备 DB2 关系与 GPUI 应用/复位尚未接通，本阶段不计为 NPC 完整装备迁移。

- NPC 头部/背部装备：实际 CreatureDisplayInfo → NPCModelItemSlotDisplayInfo → ItemDisplayInfo → ModelFileData 关联，唯一模型及唯一材质纹理映射，MD21/SKA1 父骨骼刚性附着。78 项测试（1 项实时联网测试忽略）、Clippy 通过；GPUI 合成头盔验证关联、坐标、权重、替换纹理、STL 两三角形、重置及原 NPC 回归。仅支持唯一对应候选，不将种族/性别歧义、肩部、集合模型、武器和皮肤合成计为已迁移。

- NPC 种族/性别与肩部：CreatureDisplayInfoExtra、ComponentModelFileData 精确种族+性别、同种族任意性别及通用种族候选匹配；肩部仅绑定明确 PositionIndex 0/1 的左右模型到附着点 6/5，不误作集合模型。79 项测试通过（1 项实时联网忽略）、Clippy、GPUI 20资源合成实际 race/sex/左右肩/模型位置/权重/纹理/STL 四三角形及旧头盔、旧 NPC 回归通过。原版复杂集合模型与真实 NPC 验收仍未完成。

- NPC 装备集合模型：保留 M2/SKEL 骨骼 BoneNameCRC，并按原版 pivot epsilon 0.0001 + CRC 匹配父骨骼，唯一 pivot 回退、拒绝有权重但无法唯一映射的骨骼。真实装备槽和 AttachmentGeosetGroup 筛选集合子网格，保留权重及材质、纹理条、导出和复位。81 项测试（1 项实时联网忽略）、Clippy、22资源 GPUI 合成验收验证同 pivot 不同 CRC 的骨骼重排、双权重、实际 geoset801、材质47、STL五三角形，20/14/8资源旧NPC场景回归通过。真实游戏装备和皮肤合成尚未验收。

- 角色材料直接替换：ChrCustomizationElement/Material、ChrModel layout、ChrModelTextureLayer、TextureFileData UsageType0 的真实 DB2 关系，RelatedChrCustomizationChoiceID 门控；支持仅材质/门控选项，非皮肤类型直接替换，保留模型骨骼、几何组和预览状态。82 项测试（1 项实时联网忽略）、Clippy、16资源 GPUI 合成验收验证 gate 激活/移除、类型9 FDID45 替换和恢复、纹理条、OBJ/MTL PNG 实际导出，同时旧角色12资源及 NPC 集合22资源回归通过。皮肤/额外皮肤类型1/8 明确不计为迁移完成。

- 角色皮肤类型1/8：真实 ChrModelMaterial 画布、CharComponentTextureSections 分区与位掩码、ChrModelTextureLayer 混合模式/目标 ID、相关选择门控；按原 shader 实现 0/1/4/6/7/9/15 的 CPU RGBA 合成，黑色不透明底、目标顺序与有界16M画布/64M解码。生成纹理只存在本次预览，不是游戏 FileDataID，支持实际纹理条预览、独立 PNG、OBJ/MTL/GLTF/GLB 的既有纹理导出路径及复位。84 项测试（1 项实时联网忽略）、Clippy、18资源 GPUI 验证精确合成像素 [100,20,10,255] 和 [50,110,5,255]、PNG 与 MTL 实际纹理内容及复位；16/12角色与22 NPC集合回归通过。真实游戏皮肤、未支持 shader 模式及原版逐像素画面尚未验收。

- 固定 NPC 外观：CreatureDisplayInfoExtra 种族/性别→ChrRaceXChrModel→ChrModel→实际身体模型，保留原 NPC display ID；固定 CreatureDisplayInfoOption 选择、HD 烘焙材质资源优先（唯一 UsageType0 FDID，普通资源备用）和原版布局完整皮肤图层，初始几何组选项自动应用。装备几何组选项和附着模型保留固定肤色/纹理，重置恢复固定外观。86 项测试（1 项实时联网忽略）、Clippy、24资源真实 GPUI 合成场景验证身体模型42而原显示模型45、固定几何组、HD纹理48的实像素、装备切换/复位与OBJ/MTL PNG，22/8 NPC和18皮肤回归通过。实际WoW客户端/高级头盔及手持物品仍待验收或迁移。

- NPC 手持游戏物品：保留具体 Creature ID（共享 display 时不混用），Creature.AlwaysItem 数组→ItemModifiedAppearance 默认0/最低 modifier→ItemAppearance→ItemDisplayInfo 实际模型与材质；原版主手1（游戏内弓类按原版左手2）、副手2/0附件映射。87 项测试（1 项实时联网忽略）、Clippy、20资源实际 WDC 数值数组合成 GPUI 场景验证模型48/49/50、手部/副手附件坐标、STL和复位，24/22/8旧NPC场景回归通过。用户正在运行旧根exe，编译链接成功的新中间exe独立验收，根exe未覆盖。

- NPC 头盔可见性：ItemDisplayInfo HelmetGeosetVis[性别] 与 CreatureDisplayInfoExtra 种族/性别、HelmetGeosetData 的真实规则关联，精确隐藏身体 group*100+1..99，保留附加模型并在复位恢复固定 NPC 外观。88 项测试（1项实时联网忽略）、Clippy、新独立程序25资源GPUI实际 female/race 规则隐藏头发及保留其他几何组、HD纹理及OBJ导出、24/20/22/8旧NPC回归通过。用户运行中的根exe未覆盖。

- NPC 逐装备槽复选清单：真实 NPC 槽位和值对应的显示 ID，独立控制头部/肩/衣物/主手/副手等，基于未装备模型重建，避免重复累积顶点；保留固定外观、动画骨骼和皮肤，全部复位可再次单槽启用。89 项测试（1项实时联网忽略）、Clippy、20资源GPUI真实槽位数据逐槽启用/禁用、网格数量、OBJ/MTL/PNG和复位验证，25/24/22/8资源回归通过。根可执行程序本次构建成功更新；装备皮肤分层和默认自动启用仍待完善。

- NPC 装备皮肤分区层：ItemDisplayInfoMaterialRes 元件分区、TextureFileData 与 ComponentTextureFileData 的真实种族/性别/职业候选、原版槽位优先级和布局分区，装备0/1复制层以15透明混合覆盖固定皮肤而保留底层。逐槽切换重新合成并保存生成纹理，复位恢复原HD烘焙皮肤。90 项测试（1项实时联网忽略）、Clippy、28资源 GPUI 实际验证 [10,20,30,255] 底色及 [20,125,30,191] 装备合成像素、OBJ PNG 与单槽复位；20/25/18资源回归通过。原版全部装备材质和真实游戏数据仍待验收。

- 角色型 NPC 默认装备：选中真实种族性别身体模型时自动恢复固定外观并启用所有实际装备槽，清单默认勾选，不需要额外点击应用；普通 NPC 路径保留。90 项测试、Clippy、28/25/24资源 GPUI 自动装备验收与20/8普通NPC、18角色皮肤回归通过。

- Characters 角色装备：保留 ChrRaceXChrModel 的具体角色身份，真实 ItemSparse 名称/品质/InventoryType、ItemModifiedAppearance 修饰符、ItemAppearance/Display，支持15个装备槽位、物品搜索与分页、替换/移除/清空/切换外观，复用装备关系、骨骼、材质、皮肤叠层、头盔规则与模型导出。91 项测试（1项实时联网忽略）、Clippy、24资源 GPUI 验收实际头盔选择、默认及替换模型46/48、GLB、自定义选项变化后仍装备且无重复顶点、移除恢复选定外观；16/18角色和28/20NPC回归通过。真实客户端、全种族复杂装备和其余条件模型尚待验收。

- Characters 默认自定义选项：选择实际人物模型时自动加载 DB2 选项并激活每项首个选择，复用原版默认 geoset 规则及材质/皮肤流程；手动调整或清空与既有装备保持一致。91 个测试、Clippy 及五类 GPUI 合成回归通过（角色装备、材质、皮肤、基础选项、NPC 装备皮肤）。

- Characters 外部蒙皮模型：按实际 ChrCustomizationElement → ChrCustomizationSkinnedModel 累积同一 CollectionsFileDataID 的 geoset，合并选中组及 ID0，隐藏基础模型的被替换组；复用 CRC/枢轴骨骼重映射、直接材质和合成皮肤（type8 缺失回退 type1），切换时重新计算并保留装备流程。92 个测试（1 个实时网络忽略）、Clippy、25 资源 GPUI 实际 DB2 合成夹具验证基础组隐藏、权重/关节、直接纹理、GLB 和复位；24/18/28 资源装备/皮肤回归通过。真实客户端和复合组合仍待验收。

- Characters 条件身体模型：按实际 ChrCustomizationCondModel → CreatureModelData → FileDataID，首个活动选项触发替代身体；加载新骨架并重置旧动画，继承选择/材质/装备，取消选项恢复基础身体；RAW 保持原始文件，模型导出使用当前实际 ID。93 个测试、Clippy，27 资源 GPUI 验证真实 DB2 切换、装备挂点随身体从 x=2 移至 x=7、GLB 与恢复，25/24/28 资源回归通过。真实 WoW 客户端仍待验收。

- WMO 附属模型组：读取 MODS/MODD/MODI/MODN，独立多选、同一 FileDataID 多实例、姿态四元数与位置/缩放转换，基础组保持，当前合并模型可导出，现代 CASC 与按名旧版 M2 路径复用现有解析器；限制 4096 个预览实例和顶点/索引预算，缺失资源明确报告。95 个测试、Clippy、5 资源 GPUI 验证两组实例、GLB 与复位，27 资源条件模型回归通过。原版独立模型文件及 placement CSV 的导出待下一阶段，实际客户端仍未验收。

- WMO 原版布局导出：所选组的根 WMO 单独 OBJ/MTL，唯一子模型输出 models/file_ID.obj（含材质及纹理），file_ID_ModelPlacementInformation.csv 使用原版分号表头、未转换 WoW 位置与 WXYZ 四元数、缩放/组名/FileDataID，重复实例仅导出一份模型，失败实例跳过并计数，保留原有禁止覆盖和原子 CSV 写入。96 个测试、Clippy、5 资源 GPUI 验证两个实例的精确 CSV、分离根/子 OBJ 各三顶点、MTL/PNG、GLB 与复位；真实 Blender 导入待验收。

- 全局 WMO 地图：WDT 读取 MODF/MWMO、保留原生位置/旋转/边界/组索引，允许仅 WMO 的地图无 MAIN；按 FileDataID 或真实名称解析，Maps 显示 WMO 根模型预览，导出实际 WMO ID 与 MODF 指定的附属组独立 OBJ/CSV，RAW 仍为原始 WDT。97 个测试、Clippy、6 资源 GPUI 验证无地形、真实模型预览、仅第二组 CSV 和 RAW；5 资源普通 WMO 回归通过。原版 WMO minimap 与遭遇标记仍待迁移。

- WMO 小地图：实际 MOHD 内部 ID、MOGI 边界及 WMOMinimapTexture DB2 的 GroupNum/BlockX/BlockY/FileDataID，复用原版 2 px/单位、256 px 分块、Y 轴翻转、低层先合成及裁剪块左下锚定；限制画布和块数量，部分缺失保留其他有效块。Maps 显示小地图，无数据回退 3D，Models 提供 WMO 导出及附属组/角色装备控件；原分辨率 PNG + 世界坐标/原始 MODF JSON。98 个测试、Clippy、9 资源 GPUI 512px 精确合成和 PNG/JSON 验收，6/24 资源回归通过。遭遇标记、非整数像素亚像素细节及真实客户端仍待验收。

- ADT 原版 RAW 分块：按 MAID FileDataID 优先、实际 Listfile 命名回退解析地形 root、TEX0、OBJ0、OBJ1、LOD；MPHD 中明确存在的 LGT/OCC/FOGS/MPV/TEX/WDL/PD4 与 WDT 本体仅导出一次，按安全文件名原字节保存，不需要先解析网格，遵守禁止覆盖。99 个测试、Clippy、13 资源 GPUI 验证第二瓦片命名回退、12 个 RAW 文件逐字节相等，并通过原 8 资源场景/高度/液体回归。真实客户端仍待验收。

- ADT 场景子模型：通过实际名称资源（MDX 名称回退 M2）或 FileDataID 解析 M2/WMO，按每个 WMO 选择的 doodad set 序列建立独立嵌套场景目录，包含原版默认组0及指定组；父级 CSV 写入真实 DoodadSetIndexes/DoodadSetNames 和相对 OBJ 路径，子 WMO CSV 及自身子模型与材质可供 Blender 递归导入。99 个测试、Clippy、10 资源 GPUI 验证旧名称和两个不同组的嵌套布局；13 资源 RAW/地形场景回归通过。真实 Blender 导入仍待验收。

- Blender 插件兼容：原插件读取 liquid_瓦片坐标.json，Rust 地图导出改为原版文件名，插件保留旧 Rust _LiquidInformation.json 回退；Rust OBJ 标识后按实际模型路径区分 material_N，真实纹理按路径区分，避免跨模型同名材质和不同目录同名纹理错绑。插件升级 0.3.17，Windows 便携打包包含可安装 ZIP。99 Rust 测试、3 Python 测试、Clippy、10 资源 GPUI 场景回归及静态文件契约验收（6 OBJ、6 CSV 布局行、261 个路径隔离材质、液体 JSON）；ZIP 六文件 CRC 检查通过。当前电脑未发现 Blender，尚未做实际 bpy 导入或安装。

- Legacy BLP1 调色板纹理：处理 156 字节头、独立 BGR 调色板与 0/1/4/8-bit alpha、mip 和原有像素/偏移预算，复用 GPUI 通道掩码、RAW/PNG/WebP 和批量导出。100 个 Rust 测试、Clippy 及 BLP1/BLP2 两类真实合成 CASC 纹理验收通过。相较原 JS 的 BLP2-only 路径属于兼容扩展；JPEG 型 BLP1 下一阶段处理。参考 [BLP 格式实现文档](https://github.com/NCrashed/JuicyPixels-blp/blob/master/docs/format.md)。

- Legacy BLP1 JPEG：复用已经锁定的 zune-core 0.5.6 / zune-jpeg 0.5.19，读取共享 JPEG 前缀与独立 mip，对尺寸和压缩字节设限；四分量按原始 BGRA 解码并尊重 alpha 标识，普通三分量 JPEG 输出 RGB。101 个 Rust 测试、Clippy、完全合成四分量真实 GPUI 验证精确 RGBA、通道 WebP/RAW，BLP1 调色板及 BLP2 双回归通过。BLP0 分离 mip 和异常遗留编码、真实游戏数据仍待验收。

- Maps 遭遇标记：按实际 JournalInstance.MapID、JournalEncounter.UiMapID/Map、UiMapAssignment.Region/UiMin/UiMax 解析本地语言名称，优先表面且较小的对应区域；采用原版地形坐标与全局 WMO 逆变换投影，网格和小地图显示红色标记及悬浮名称。103 个 Rust 测试、Clippy 和13资源 GPUI 验证实际 DB2 非原点 WMO 中心投影，9资源小地图回归通过；真实副本与跨层标记仍待验收。

- Maps 导出质量：地形无纹理、实际 minimap 512、ADT LoD CPU 1K、CPU 4K 可选，64/128/512/1024/2048/4096 高度图分辨率可选并本地持久化；CPU 烘焙和高度图按行检查取消。104 个 Rust 测试、Clippy，10 资源 GPUI 验证128接缝、无纹理场景、真实512小地图和4096 CPU纹理及原默认流程，10 资源嵌套场景回归通过。原版 Alpha Maps、复杂 GPU/8K/16K 烘焙仍待迁移。

- Maps Alpha Maps：按原版默认分块模式每四层权重打包 64×64 RGBA，MCNK flag15 边缘规则、真实 MTXP 层缩放/高度参数、MHID 高度纹理、MCCV 顶点色，逐块局部 UV 和原版 tex_瓦片_块 PNG/JSON 材质名，唯一纹理文件去重。Blender 0.3.18 按原始材质名查元数据，不破坏路径隔离。105 个 Rust 测试、3 Python 测试、Clippy、10 资源 GPUI 验证 MCAL/MTXP/MCCV 精确权重及256块布局、10 资源嵌套场景回归；静态 Blender 文件契约和6文件ZIP通过。Blender 实际节点渲染尚未验证，8层以上混合及合并 Alpha Maps 待进一步验收。

- Maps CPU 着色烘焙：原版 adt.fragment.shader/old.shader 的八层权重归一化、WDT flag 0x80 高度竞争混合、MTXP 高度参数及 MCCV BGRA 三角形插值着色，漫反射与高度纹理双线性采样；新增1K着色CPU选项并改善4K CPU，原ADT LoD保留轻量模式。106 个测试、Clippy、10资源真实合成 MCAL/MTXP/MCCV 精确颜色和10资源4K质量回归通过。属于CPU近似，不宣称原版GPU逐像素等价；8K/16K分块待迁移。

- Maps 8K/16K 高分辨率：High 8192 与 Ultra 16384 持久化选择，复用 CPU 八层着色，每块分别烘焙并输出 512×512 / 1024×1024 PNG，局部 UV、原版 tex_瓦片_块材质及 MTL，空白块无纹理，逐扫描行和块支持取消，不分配整张 8K/16K 图。106 项 Rust 测试、Clippy、10 资源合成 GPUI 两块实测通过（精确 RGBA、尺寸、材质、无整图，普通地图导出回归通过）。完整 256 块真实游戏数据耗时及 GPU 像素等价仍未验证；保留原 1K LoD 默认模式。

- Maps 选区 PNG 拼接：原版 512px 小地图瓦片，按选区包围盒及转置 XY 排布，未选/不可用瓦片保持透明，原版排序索引 MD5 八位命名，Map DB2 地图 ID/名称/目录、图像尺寸与世界坐标四角 JSON。复用 Cargo.lock 已有 png 0.18.1/md5 0.8.0，逐瓦片行流式写入，最大瓦片行仅 64 MiB，取消不保留未完成文件。107 项 Rust 测试、Clippy、10 资源 GPUI 两真实合成小地图及普通地图回归通过；完整世界实际资源/性能未验收。

- Maps Alpha Maps 整图合并模式：与原版 splitAlphaMaps=false 一致，16×16 个 64px RGBA 权重块合并为 1024×1024 图，支持多权重图后缀、局部边缘修正、整瓦片 UV 与单一 tex_瓦片材质，JSON 每层 chunkIndex 及每块 MCCV shading 元数据。107 项 Rust 测试、Clippy、10 资源 GPUI 分块/整图精确边缘像素和 JSON/OBJ/MTL 验收通过。Blender 插件现有每块材质混合器尚不支持合并图层的分块选择，建议 Blender 使用分块 Alpha Maps，整图供外部工具处理；下一阶段完善导入器。

- Blender 0.3.19：兼容原版与 Rust 整图 Alpha Maps，按 OBJ 的 chunk_row_col 或数字块索引分组图层，基于 OBJ 路径分配独立材质，保持权重图全局 UV，漫反射/高度映射还原每块局部重复及偏移，RGBA 权重使用 CHANNEL_PACKED。4 个 Python 测试、合成分块及整图的 2 OBJ/1 placement 文件契约、6 文件插件 ZIP 验证通过。真实 Blender 节点渲染仍需安装 Blender 后验收；未宣称渲染像素等价。

- WDC2/1SLC 稀疏 DB2：按绝对偏移表位置与 header min/max ID 的密集索引，跳过空槽、有效记录位置/长度校验、外部 ID 顺序或索引派生 ID，保留关系、复制记录和 DBD 内联字符串/数值；范围/重复 ID/截断拒绝，维持 WDC3–5 原路径。参考原版 WDCReader 与 [Erorus DB2 reader](https://github.com/erorus/db2/blob/master/src/Erorus/DB2/Reader.php)。108 项 Rust 测试、Clippy、10 资源 WDC2 稀疏 Map.db2 实际合成 GPUI 地图目录、扩展筛选、小地图与拼接回归通过；未验证实际历史客户端及非一致记录计数/压缩稀疏布局。

- Help/Changelog：顶部恢复原版入口，离线内嵌 11 篇原版 KB（按 KB ID/标题/标签搜索）及原版更新日志，提供独立 Rust 双语快速开始和明确原版 JavaScript 参考提示，分页及窄窗自适应，返回原资源状态。109 项 Rust 测试、Clippy、GPUI 支持页面切换和 WDC2 地图目录/导出回归通过；原文 Markdown 图片/网页交互未复刻。

- Data 跨页选择：按 DBC 原始记录序号、WDC 稳定记录 ID 保存选择，换页/筛选保留并高亮当前可见记录，显示总选择数与清除按钮。8192 行或 16 MiB 上限，CSV/SQL 导出涵盖所有已选记录而非仅当前页。109 项 Rust 测试、Clippy、真实合成 65 记录 GPUI HouseDecor 分页筛选、双页 CSV/SQL 文件及清空验收通过。

- Data 可选建表 SQL：默认始终仅 INSERT；明确选择包含 DROP/CREATE TABLE 后，仅生成所选/整表 SQL 文件，界面提醒执行会替换现有表，剪贴板仍仅 INSERT。按 DBD 类型处理有符号/无符号整数宽度、浮点和 TEXT 数组/字符串，标记 ID 主键，安全引用标识符；不执行数据库语句。110 项 Rust 测试、Clippy、65 记录 GPUI 选中及整表 DDL 与默认 INSERT 导出验收通过。

- Zones 批量：跨筛选/分页保留区域选择及每区相位，原版 Zone_地图ID_名称_内部名_Phase 命名、安全路径组件；顺序有界渲染完整底图及叠加层，独立于预览开关，PNG/无损 WebP 文件原子写入；支持取消、失败继续、默认不覆盖及统计。111 项 Rust 测试、Clippy，两真实合成区域不同相位/透明叠加 PNG/WebP 逐像素、重名不覆盖与现有单区图层 GPUI 验收通过。

- Settings：顶部恢复独立设置入口，默认导出目录（选中本地目录时批量直达、单文件对话框默认打开），独立界面和游戏语言、PNG/WebP/RAW 与 OBJ/glTF/GLB/STL/RAW 格式持久化，现有各资源菜单同步保存。覆盖文件、DROP/CREATE SQL 仍每次启动默认关闭，显式启用；无网络、密钥或游戏文件写入。111 项 Rust 测试（含本地设置回读）、Clippy、GPUI 设置与两个区域配置目录实际导出、Data 默认/显式 SQL 回归通过；原版其余高级设置与真实视觉仍待验收。

- Data 字段筛选：支持原版 列名:值 语法、双引号包含空格、列名/文本不区分大小写、多列 AND 与普通搜索共同匹配；可选持久化正则，复用已锁定 regex 1.13.2，编译/缓存限制，非法或不支持的正则回退普通文本匹配。跨筛选选择仍按稳定记录 ID 保存。112 项 Rust 测试、Clippy、65 条 WDC 合成 GPUI 列筛选、正则、选择保留及 CSV/SQL 回归通过。Rust regex 不支持 JS 的回溯引用和环视，原版其他资源列表正则见后续完成记录。

- Maps 数据库场景物件：独立 ADT M2/WMO 和 GameObjects 勾选，后者显式启用；真实 Map DB2 ID 对应 GameObjects.OwnerID，DisplayID 关联 GameObjectDisplayInfo.FileDataID，使用原版 MAP_OFFSET 与选定瓦片严格内部范围筛选，保留 Pos、Rot 四元数和 Scale、记录 ID、Type=gobj，复用已验证 M2 模型导出及 Blender CSV 契约。未知地图 ID/Listfile 明确提示，无法解析模型跳过并计数。113 项 Rust 测试、Clippy、12 资源合成两瓦片真实 GPUI 浮点/数组 DB2 及 GOBJ OBJ/CSV、Python Blender 文件契约和既有嵌套 WMO 场景回归通过；真实游戏物件和 Blender 渲染未验证。字段参考 [GameObjects](https://github.com/wowdev/WoWDBDefs/blob/master/definitions/GameObjects.dbd)、[GameObjectDisplayInfo](https://github.com/wowdev/WoWDBDefs/blob/master/definitions/GameObjectDisplayInfo.dbd) 与原版 tab_maps/ADTExporter。

- 全局正则筛选：Settings/资源搜索/数据表共用持久化开关，抽取同一受限 matcher，应用于原始 FDID/路径、分类交集、Map ID/地图名、角色/物品/装饰目录与成员 ID、Zones、安装文件、角色装备选择和 Data 列搜索；无效正则回退普通匹配，普通 ID 保持准确数字匹配。114 项 Rust 测试、Clippy、GPUI 实际模型目录正则 ID 交集/普通筛选恢复以及 65 记录 Data 列筛选/导出回归通过。外部 JS 环视/回溯引用不支持。

- M2 碰撞网格：显式可选现代 MD21 碰撞三角索引、位置及法线数组，边界/数值/索引验证，坐标转换与既有 WoW -> OBJ 一致；面法线逐三角扩展，缺法线按几何计算。OBJ/STL 主模型导出可附带独立 file_ID.phys.obj，默认关闭，缺碰撞给出提示，不覆盖已有文件。115 项 Rust 测试、Clippy、实际合成 MD21 4 资源 GPUI 碰撞 OBJ 坐标与法线、独立主 OBJ/MTL 和数据回归通过；WMO 内嵌附属碰撞尚待迁移。

- Maps 细化场景导出：保留穴洞、液体 JSON、子 M2 碰撞 OBJ 独立开关；默认保留原 Rust 穴洞/液体行为，碰撞默认关闭，与模型碰撞选项共用开关。115 项 Rust 测试、Clippy、12 资源 GPUI 实际低分辨率穴洞 65520/填平65536个三角形、液体 JSON 有无、独立子 M2 PHY OBJ 有无与普通地图回归通过；WMO 内嵌物件碰撞与原版 GPU 渲染尚未迁移。

- 旧版 M2 碰撞：复用现代碰撞解析及独立 PHY OBJ，按原版 M2LegacyLoader 的版本头布局解析 MD20 256/257、260–263、264 的碰撞头偏移，保留坐标转换与顶点/面法线及数值边界。116 项 Rust 测试、Clippy、合成 MD20 264 + 命名外部 SKIN/BLP 的实际 4 资源 GPUI 碰撞 OBJ 与正常模型、Data 导出回归通过；256/257/260/263 为合成单位测试，真实历史客户端未验收。

- WMO 子模型碰撞：复用 M2 现代/旧版碰撞数组及独立 PHY OBJ 导出，在 WMO 场景、全局 WMO 和 ADT 嵌套场景共享默认关闭的开关。每个场景按子模型 ID 去重；无碰撞跳过，失败计入缺失而保留可用视觉模型与放置 CSV。116 项 Rust 测试及 Clippy 通过；独立 WMO 5 资源、嵌套地图 10 资源的开启与默认关闭共四个实际 GPUI 合成验收通过。原始游戏资产尚未实测。

- WotLK MD20 264 骨骼与动画：复用现代骨架及 STEP/LINEAR 轨道解析，按模型名 + 四位动画 ID + 两位变体名绑定旧版外部 ANIM（参考 [pywowlib](https://github.com/wowdev/pywowlib/blob/master/m2_file.py)），按需读取外部轨道，缺失计数。117 项 Rust 测试、Clippy；实际 5 资源 GPUI 读取嵌入与命名外部两段动画、姿态、播放/暂停及还原，目录 GLB 输出验证 1 个 skin 与 2 段 animations；现代 AFID 和旧版碰撞回归通过。旧 256/257、260–263 单时间轴动画、全局序列/Hermite、别名轨道及历史客户端实测待后续。

- Vanilla/TBC MD20 256/257 与 260–263 骨骼动画：读取内联 SKIN、旧骨骼头和绝对时间序列，按 inclusive key range 分割为相对时间，复用现有 STEP/LINEAR 解码和坐标转换；常量关键帧时间归零、重复时间保留末值，坏索引/逆序/预算拒绝。未提供区间内实际关键帧的轨道显式报告而不伪造边界；全局序列及 Hermite 等暂未支持。118 项 Rust 测试/Clippy；实际 256、260 合成 CASC 各四资源 GPUI 动画、目录 GLB（骨骼与双动画）通过，264 与现代 AFID 回归通过。其余四个版本为单元测试，真实旧客户端待验收。

- M2/SKEL 动画别名：原版 0x40 aliasNext 解析有界多级别名，目标动画源 ID/变体与输出 clip 身份分离，使用显式别名描述符或目标轨道，每个命名/AFID 外部文件读取一次。无效或循环别名计为不支持而保留其它模型及动画；零时长别名沿用目标时长。119 项测试、Clippy，实际 MD20 264 合成 5 资源 GPUI 内嵌/外部别名及循环跳过通过，GLB 核验 4 段有效动画和骨骼；普通 264 及现代 AFID 回归通过。历史真实客户端及完全独立全局时钟仍待验收。

- M2/SKEL 全局循环轨道：读取 MD20/MD21 与 SKS1 的周期，STEP/LINEAR 轨道按 clip 从零相位循环铺展为有界本地时间，核心与 GPUI 共用原已锁定 Euclid 的四元数采样；周期零/单关键帧按常量，越界或超预算报告不支持。GLB 与预览共享相同关键帧，非连续相位在周期边界为 1ms 过渡，不声称跨 clip 的独立连续时钟或 Hermite/Bezier 完整支持。120 项测试、Clippy；实际合成 256 与 264 GPUI 两个 500ms 循环和双动画 GLB（各 7 键、0–1s）通过，别名及现代 AFID 回归通过。真实客户端仍待验收。

- 原版模型的纹理/Alpha/动画导出选项：Models 导出面板和 Maps 子模型共享本地持久偏好，纹理关闭不读取/写入 PNG，Alpha 关闭输出不透明 RGB 保留色值，glTF/GLB 动画关闭保留 skin 和骨骼、跳过外部轨道读取；WMO 根及嵌套模型沿用设置，地图地形 atlas 独立。默认继续保持 Rust 已有全开启行为（原 JS 动画默认关闭，现可自由切换）。120 项测试、Clippy；实际合成 GPUI 验证无纹理/动画 GLB、Alpha 128/255 OBJ PNG、完整双动画 GLB、WMO/ADT 子模型关闭纹理和默认碰撞四项路径共五场景通过。原版 Apply pose、RAW 依赖选项与拆分 WMO 组待后续。

- 原版 Apply pose：OBJ/STL 当前所选动画时间与可见组按已验证的 CPU 骨骼矩阵烘焙位置及归一化混合法线（原版 mat3 不含平移），不修改预览绑定模型、UV、碰撞附加网格或 glTF/GLB 骨骼动画；无权重顶点保持原状，超 20 万顶点/无效姿态明确报错可关闭开关，默认开启并持久化。121 项 Rust 测试、Clippy；实际 5 资源 GPUI 验证 500ms 平移+90°法线旋转、STL 坐标、关闭后绑定 OBJ、GLB 骨骼及 2 动画且保持原始顶点，普通模型选项和 AFID 回归通过。真实客户端/GPU 变形对照待验收。

- 现代 M2 RAW 依赖导出：Models RAW 独立设置（默认关闭，保留单文件行为），按原始 SFID 主皮肤/LOD、TXID 原始 BLP、SKID/SKPD 骨架及父骨架、BFID、AFID 动画 ID 与变体输出；使用安全的 FileDataID 文件名，保持字节不变，骨架链与总依赖有界、去重读取、缺失记录、取消和禁止覆盖。清单提供原版分组字段与完整父子关系，普通 RAW 不附带依赖。122 项 Rust 测试和 Clippy 通过；合成 CASC GPUI 验证 M2/SKIN/BLP/ANIM 字节完全一致、默认和普通 RAW 不附带清单，既有 AFID 动画预览回归通过；嵌套骨架/LOD/BFID/缺失/重复/取消使用合成单测。旧版名称依赖及 WMO RAW 尚待继续，真实客户端资产仍未验收。
- 现代 WMO RAW：原始根、全部 DIFG 组（含 LOD，忽略空 ID）、原始材质 BLP、全部 doodad set 的去重子模型及选定现代 M2 依赖；支持名称解析、缺失位置/文件报告、原始分组及父子清单、相同文件复用、不覆盖/取消和 8192 项待处理上限。WMO RAW 纹理开关遵循现有偏好，组/子模型单独可选，关闭全部即单文件；M2/普通 RAW 行为保持。123 项 Rust 测试、Clippy 和实际 GPUI 合成 WMO、M2 RAW 与常规 WMO 子模型/CSV 回归通过，验证 5 源 WMO 根/组/BLP/子 M2/SKIN 字节完全相同、共享纹理及子模型去重。合成单测覆盖 LOD 和仅组导出。旧版名称依赖、M3/MDX 子模型的额外原始依赖及真实游戏资源仍待验收。
- 旧版名称 RAW：MD20 256/257/260–264 复用原始内嵌纹理路径解析，264 可选全部命名 .skin 和实际待解析的 .anim（保留动作 ID/变体）；WMO XTOM 名称与 _000.wmo 组、名称 doodad 及选定依赖使用当前 MPQ/CASC listfile 解析，保留原始 filePath/path、组索引、缺失记录且 MPQ ID 标记为源目录索引而非真实 FileDataID。安全 ID 文件名、原始字节、默认单文件及现代模型行为保持。125 项 Rust 测试及 Clippy 通过，实际合成 CASC legacy MD20/WMO、现代 M2/WMO 与 12 资源 MPQ 五项 GPUI RAW 验证通过；旧版 WMO 测试的搜索关键词已限定根文件名以避免同名组匹配。原始嵌入纹理及已知模型依赖可导出，未验证全部历史替换皮肤、M3/MDX 额外依赖及真实游戏安装。
- WMO 按组拆分 OBJ：原版 Models OBJ 的 Split WMO Groups 独立持久化开关（默认关闭），按可见 group 编号分别生成紧凑顶点及重映射索引的 OBJ，所有组共享一个 MTL 和去重纹理，保持共享材质索引。选中 doodad set 时导出拆分根组并保留独立子模型和原始摆放 CSV；ADT 场景仍以合并 WMO OBJ 保持引用兼容。安全 ID 与组号文件名、不覆盖、逐组取消。126 项 Rust 测试、Clippy 与四项实际 GPUI 合成验证通过：双组共享 MTL/PNG 与隐藏组、拆分场景子模型和 CSV、常规 WMO、ADT 嵌套 WMO；实际游戏 WMO 名称及 Blender/UE 验收仍待补充。