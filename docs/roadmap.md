# 重构路线图

阶段不绑定臆测日期。每个阶段在 rust 分支提交可运行增量，并更新本文件；没有证据不标记完成。旧 JS 应用保留至 M7 等价验收。

| 阶段 | 任务 | 退出条件 | 状态 |
| --- | --- | --- | --- |
| M0 | 文档、分支、规范 | docs 索引、契约、风险、AGENTS.md 落地 | 已完成（文档与分支） |
| M1 | Cargo workspace + GPUI 最小程序 + 3D 可行性原型 | Windows debug/release 启动、源加载、图像原型旋转/resize、依赖锁定、CI/core 测试可用 | 已完成（基础 smoke 验收通过；IME/多 DPI 专项随实际控件测试） |
| M2 | 资源读取与列表 | 本地 CASC build/root/encoding/index/BLTE 与 listfile；远程 CDN 和缓存逐项接入；同一 FDID 原始 SHA-256 对照，进度/取消/错误可用 | 基础完成（合成本地/CDN/加密端到端通过；真实客户端 SHA-256 对照待样本） |
| M3 | BLP/原始/纹理导出闭环 | 搜索 → 预览 → PNG/RAW；像素对照、覆盖/共享/失败机制检查 | 基础完成（合成像素/字节和批量重试通过；真实样本及部分旧选项待补） |
| M4 | 模型解析及导出 | M2/WMO mesh、贴图、几何、骨骼/动画分任务；OBJ/glTF/GLB/STL；实际 Blender/UE 导入、基本模型预览 | 基础完成（网格、骨骼、动画、四格式合成闭环通过；完整材质/真实导入待补） |
| M5 | 地图与场景 | WDT/ADT、地形/遮罩/高度图、摆放 CSV、液体等；相邻瓦片和旋转验证；地图预览基本可用 | 基础完成（合成地图端到端通过；真实客户端及导入等价待测） |
| M6 | 剩余功能与旧版本 | MPQ/legacy 模型、角色/NPC/物品/装饰、DB2、音视频/字体/文本/安装清单等全矩阵；已知不等价差异明确列出 | 进行中 |
| M7 | 打包与迁移 | Windows 可安装/可移植软件、配置导入、发布说明及许可；旧功能清单逐项通过，关键性能基线对比；回滚方案 | 未开始 |

## M1 开工清单（下一步）

- [x] 确认 Windows MSVC、SDK、GPU；实际运行原生 GPUI 应用和预览示例，记录 Rust/GPUI 版本（无额外 patch）。
- [x] 初始化最小 Cargo workspace（app/core；其他 crate 在需要时建立），rust-toolchain.toml、Cargo.lock 和 .gitignore。
- [x] GPUI 应用窗口、源选择导航、后台 manifest 读取、可取消任务状态和错误提示；配置按实际需求后续加入。
- [x] 3D 原型：独立 CPU 透视三角形生成 BGRA 帧并传入 GPUI；真实窗口自动旋转、resize、重绘通过，已测 CPU 投影耗时并请求释放旧图，见 ADR-005。最终 3D GPU 后端待 M4。
- [x] Rust 独立 CI 已新增；本地 fmt/check/clippy/test、合成测试、debug/release 构建和 release 源加载 smoke test 已通过。
- [x] 基础验收见 [development.md](development.md)。源加载、3D 窗口和 release 已实际通过。原生目录对话框、不同 DPI 设置、中文 IME 不虚报通过，作为 M2/M7 的 UI 专项验收。

## 风险与依赖顺序

- 先验证 GPUI Windows 构建和 3D 互操作，避免完成 UI 后再发现预览不可行。
- CASC/BLTE → BLP → M2/WMO → ADT/WDT；地图依赖先完成模型与纹理基础。DB2 的最小必要表可提前实现，不必等 M6。
- 旧游戏版本、特殊材质和动画格式覆盖最易出现长尾问题，建立样本清单再扩展。
- 大地图 I/O、内存、渲染不同步需分别基准；资源处理可靠后再优化。
- 每次 milestone 结束：检查实体功能、文档状态、代码质量、合法依赖和正确提交信息；不自动合并 main 或推送。

## 本阶段验收

M0 仅包含文档和 Git 分支设置。M1 已新增 Rust 业务代码和独立构建，不修改原有 JS 业务代码。已核实分支 rust 与 main 的基线一致、文档文件均存在、索引链接有效；M0 阶段未执行 Rust 构建与测试（当时 workspace 尚未创建）。用户如选择新的优先事项，更新任务表与相关设计记录。

## M2 初步进展

- 新建 storage crate，仅在需要时拆分。BLTE 单块与多块 N/Z 解码、编码键和非零块 MD5、压缩/解压长度与输出上限已实现；复用 flate2 1.2.0 和 md5 0.8.0。
- 两项合成测试与 storage Clippy 均通过；E 加密及 F 递归明确返回 Unsupported，不伪造数据。
- 本地 journal index、build config 与 data.XXX 按完整 encoding key 读取已完成，合成归档回环与 storage Clippy 通过（累计 3 项测试）。encoding 表内容键与多个编码键映射、TSFM v0/1/2 及 legacy root 解析已实现，按 locale/LowViolence 标志选择，累计 5 项 storage 测试通过。本地 build 串联完成：配置→encoding/root→FileDataID→归档→BLTE→内容 MD5，完整合成目录读取通过（累计 6 项 storage 测试），GPUI 现已接入 build 选择、13 语言、分页 FileDataID 列表及原始内容验证检查；真实窗口 Build Smoke 对合成目录加载 1 项资源并验证 FileDataID 42 的 21 字节内容。全 workspace 9 项测试及 Clippy 通过。已支持导入有界文本 listfile、路径/ID 查询、后台过滤、分页，真实窗口 smoke 筛出 FileDataID 42；全 workspace 10 项测试通过。远程 HTTPS 版本/CDN 描述符与归档索引解析、精确 Range 和下载上限已通过合成 HTTP 测试；公网 opt-in 只查询 wow/us 元数据，返回 12.1.7.71586 与 2 个 HTTPS 主机。远程 build 核心已串联与本地共用的 encoding/root 校验，支持按需归档索引、精确 Range、主机失败切换、可取消读取和配额限制的校验缓存。合成归档 Range/缓存回环通过（累计 10 项 storage 测试，另有公网描述符 opt-in 已通过）。远程 UI 已接入 5 区域/12 产品与本地同款资源列表、筛选、检查；支持独立 2GiB 配额缓存及 CDN 请求间取消。全 workspace 13 项测试（公网元数据单独 opt-in）和本地窗口回归通过。已支持原项目的二进制 listfile ID 索引与 7 种字符串桶目录导入；有界偏移校验，二进制合成列表真实窗口筛选通过。本地/远程共用合成 fixture 已通过完整远程 build 配置、encoding/root 和 FileDataID 内容验证（累计 12 项 storage 测试，另有公网元数据 opt-in）。TACT 及实际客户端内容对照仍待。

- TACT E Salsa20：支持用户导入文本/JSON 密钥，16/32 字节密钥与原实现合成向量一致；本地/远程 BLTE 共享解密及完整性校验。缺密钥或无效密钥报错，不输出伪造的零填充内容。13 项 storage 测试通过（真实元数据 opt-in 单独通过），全 workspace 16 项测试、fmt/check/Clippy 通过；真实 GPUI 加密和普通合成 CASC 窗口均成功解析 FDID 42 的 21 字节内容并筛选 listfile。当前机器未找到实际 WoW 安装目录，真实客户端新旧 SHA-256 对照及大数据压力测试留待有样本时补验；M2 基础验收完成，继续 M3。

## M3 开发进展

- BLP2 核心支持 BGRA、调色板 alpha 0/1/4/8、BC1/BC2/BC3（DXT1/3/5）、mip 和 RGBA 通道 mask；16M 像素限制、严格范围/长度检查。复用无额外依赖的 bcdec_rs 0.2.1（image DDS 解码不保留 BC1 alpha），复用现有 image 0.25.10 输出 PNG/WebP 无损。4-bit alpha 正确扩展至 0–255，修正旧 JS 的奇数索引/低精度问题；BC 插值舍入可与旧实现有 1 值差异，真实样本对照待补验。
- GPUI 实际资源预览、mip/通道选择、原生保存对话框与临时文件原子不覆盖输出；RAW 不改变原始字节。全 workspace 21 项测试、check/Clippy 通过，实际窗口合成 CASC 读取并切换 mip/通道、RAW/PNG/WebP 逐字节/像素验证通过。批量、显式覆盖、取消恢复继续实施。

- GPUI 多选和分页选择，逐文件批量 RAW/PNG/WebP（默认 mip0/RGBA），显式覆盖开关默认关闭；同目录临时文件写完再落盘。失败不中断其他文件，取消后未完成 ID 保留，成功 ID 移出选择；真实窗口批量 PNG 与源像素一致，故意冲突失败后保留 ID，开启覆盖重试通过。22 项 workspace 测试、fmt/check/Clippy 通过。真实 WoW BLP 样本、原生对话框手动验证、旧版质量可调 WebP、BLP 元数据 sidecar/剪贴板及目录层级保留列入后续等价性清单；M3 基础验收完成，继续 M4。

## M4 开发进展

- 现代 M2 MD21/SFID/TXID + SKIN 静态网格解析，双重索引、geoset、UV1/2、顶点权重/关节原始数据及材质层解析；WMO V17 MOHD/GFID/MOMT + MOGP 子块、MOBA（含扩展材质 ID），逐组读取后合并索引。坐标与旧实现一致 (x,z,-y)；全部范围、数组长度、有限浮点及聚合预算校验。4 项新合成模型测试，全 workspace 26 项测试、fmt/check/Clippy 通过。后续实现实际预览、文件导出及动画/骨骼。

- 静态 M2/WMO 真实 GPUI 预览已接入，CPU 有界深度缓冲绘制、旋转/缩放、较大模型采样提示；当前机器 Intel HD 3000 下先以 GPUI 图像通道运行，不宣称完整 GPU 材质/动画渲染。支持 OBJ/MTL、二进制 STL、glTF 外部缓冲及 GLB 内嵌 PNG，保留材质层元数据；可用纹理提取、缺失纹理计数、原子提交及显式覆盖。29 项 workspace 测试、真实窗口 6 资源合成 CASC（M2/SKIN/BLP/WMO 两组）旋转/缩放和所有导出通过。Khronos glTF Validator 2.0.0-dev.3.10 验证 M2 glTF/GLB 与 WMO GLB 均 0 error、0 warning（未使用 UV 信息提示）；本机未安装 Blender/UE，实际导入待补验。下一步骨骼与动画。

- M2 内嵌骨骼和 SKEL/SKPD 父链解析、骨骼父子结构与枢轴校验、内部 STEP/LINEAR 平移/旋转/缩放轨道；glTF/GLB JOINTS_0/WEIGHTS_0、逆绑定矩阵、关节节点和动画通道。合成单骨骼双关键帧、真实窗口全格式导出、官方 Khronos 校验 glTF/GLB 零错误零警告；30 项 workspace 测试及 check/Clippy 通过。外部 AFID/ANIM、全局序列/样条、动画预览仍继续实现。

- AFID 外部动画 raw/AFM2/AFSB 按需读取并归并 SKEL 子轨道，glTF/GLB 使用实际解析后的骨骼动画；缺失或不支持轨道计数。复用已有 euclid 0.22.14 完成有界 CPU 骨骼变换与播放/暂停/绑定姿势，真实 GPUI 内嵌动画和外部 AFID 两个合成窗口均通过，外部动画 glTF/GLB 经 Khronos 官方校验 0 error/0 warning。33 项 workspace 测试、check/Clippy 通过。M4 基础验收完成；全球序列/样条/alias、完整版 shader/纹理预览、geoset 选择/附件/doodad、Blender/UE 实际导入与真实数据留作等价性补验，不删除旧应用。继续 M5。

## M5 当前进展

- WDT MAIN/MAID、ADT MCNK 高度/法线/洞位、地形网格、8/16 位灰度及 FloatRGBA 高度图；相邻非对称地块共享范围和边缘像素验证通过。
- TEX0 MDID/MHID、MCAL 4/8 位及 RLE alpha、CPU diffuse atlas；验证 chunk slot 1、alpha 0/128/255 和透明空块。MH2O 液体层及 MDDF/MODF/MWDS 摆放解析、分号 CSV 与旧 Blender 导入合同验证通过。39 项 workspace 测试和 Clippy 通过；仍待 GPUI 地图选择、批量导出和实客户端/导入验证。


- GPUI WDT 地图总览、分页地块选择、多选、ADT 预览及返回；批量 Height8/16/FloatRGBA PNG + 统一范围 sidecar，场景 OBJ/MTL、TEX0 atlas、MH2O JSON、已导出 child model 的分号 CSV，单文件原子写入和可取消。实际 GPUI --smoke-map 使用 8 个合成 CASC 资源通过，验证 1024×1024 相邻高度图全部边缘像素、旋转/缩放和场景产物。39 项 workspace 测试、check、Clippy 通过。
- M5 基础完成；旧命名 ADT/WDT 的路径解析、WMO doodad set 实际子模型与名称、OBJ1/LOD、GPU 高度混合 shader、地图非 1024 可配置分辨率及真实 Blender/UE 导入仍列为等价缺口，不删除 JS。自动进入 M6。

## M6 当前进展

- MPQ 本地目录扫描、命名 listfile、确定性按归档名覆盖和删除标记处理；使用 wow-mpq 0.7.0 固定版本、禁用可选功能（MIT / Apache-2.0），避免自写多种压缩/加密。通过 GPUI 安装目录 fallback 接入，MPQ catalog index 与 CASC FDID 明确区分，支持已有 RAW/BLP2 导出；二进制差分 patch 及未命名资源、老模型路径引用仍待迁移。
- WDBC 有界记录、字符串表与 raw CSV；本地 DBD 按 build/layout 匹配、字段宽度/符号/数组/字符串及 typed DBC CSV。WDC2–5 普通固定记录的 6 种存储编码、外部/内联 ID、copy row 原始数值 CSV 和预览，显式跳过加密 section，未完成 sparse、typed WDC/关系字段与游戏数据等价。
- IN 安装清单文件/标签 bitmask、CSV；有效 UTF-8 文本有界预览/复制及 RAW 导出。44 项 workspace 测试、Clippy、fmt/check 通过，真实 GPUI --smoke-mpq 使用两份合成归档通过覆盖、路径筛选、文本 RAW、DBC raw+DBD typed CSV、IN manifest CSV。仍须继续 legacy 模型、角色/NPC/物品、其他资源；真实客户端数据待测。

- 复用现代模型的 vertices/SKIN 索引、primitive、OBJ/glTF/GLB/STL 输出；支持 MD20 256/257（Vanilla）、260–263（TBC）内嵌 view，264（WotLK）命名外部 SKIN；WMO V17 MOTX 字符串、group_000.wmo 命名组及材质。MPQ 使用二分查找的本地 catalog index，而非错误的 FDID。46 项 workspace 测试、Clippy、实际 GPUI 8 个合成 MPQ 资源的旧 M2 OBJ+BLP 和 WMO GLB 验收通过。旧动画、alpha WMO、MDX/M3 及真实版本等价仍待完成。

- Alpha MDLX 1300/1500 静态 geoset、材质/命名贴图，M3DT/MES3 的位置/法线/UV、基础 LOD 和索引；复用 OBJ/glTF/GLB/STL 及 GPUI 预览。48 项 workspace tests、Clippy、10 个合成 MPQ 文件的真实 GPUI smoke 通过（新增 file_9.glb M3、file_10.obj MDX）。M3 保持旧 exporter 静态无贴图行为，MDX 动画和 alpha WMO V14/16 仍列为差异。

- WDC 普通固定记录接入本地 DBD layout 匹配，类型化数字、float、WDC3+ 多段字符串、数组、关系/非内联 ID、copy row；提供有界逐行遍历接口供角色/物品关联，GPUI 可导入 DBD 并导出命名 CSV。49 项 workspace tests、Clippy 及 11 个合成 MPQ 文件的实际 GPUI smoke 通过，含 wdc_raw.csv / wdc_typed.csv。稀疏记录、WDC2 特殊字符串及加密 section 仍为已知差异。

- 现代 CASC 命名 DB2 与本地 WoWDBDefs 目录，按 layout 解析；角色 Race×ChrModel→Display→CreatureModelData、生物/NPC Creature→Display→ModelData、物品 Appearance→Display→ModelResourcesID/ModelFileData 及材质映射、装饰 HouseDecor→Model FDID 的基础关联目录。GPUI 分页、搜索、模型/纹理选择；生物变体按 M2 replaceable 类型 11–13 替换纹理槽。四类关系合成测试、51 项 workspace tests、Clippy 及真实 GPUI 4 资源 CASC --smoke-catalog 装饰目录到 GLB 通过。用户需本地匹配 DBD；角色材质合成/套装、NPC-装备与自定义选择、实际客户端、稀疏 WDC、完整 GPU shader 等仍待补齐。

- CASC build config install CKey/EKey、BLTE 内容校验和非 Root 文件按 CKey 读取；GPUI 安装清单按名称/标签筛选、分页、CSV、单文件及批量 RAW 导出（安全文件名、取消、失败重试），不会将安装列表索引误认为 FileDataID。52 项 workspace 测试通过；实际客户端安装文件可用性仍待验证。
- GPUI --smoke-install 使用 4 个 Root 资源及额外安装清单/非 Root 文件，实际窗口验证安装标签 CSV、按内容键提取、单文件 RAW 和批量 RAW 字节一致。

- 音视频/字体签名识别（WAV、Ogg、MP3、AVI、MP4、WebM、TTF/OTF），本地 CASC/MPQ 用户点击后以固定扩展名的临时文件请求 Windows 默认查看器；保持 RAW 导出，不运行任意资源，不自动获取或播放远程音乐。合成签名/临时文件 53 项 workspace 测试与 Clippy 通过。内嵌播放器、VP9 AVI 专用解包及字体渲染尚未迁移；真实媒体解码未验收。

- CPU 有界模型预览支持每模型最多 32 张 BLP2 漫反射缩略图（单张最大 256×256），透视校正 UV、循环采样、透明裁剪与 BGRA 颜色，旋转、缩放和骨骼姿态沿用纹理缓存。现代 M2/WMO 及旧静态解析网格共享此路径；无法解码的纹理保留原色预览。合成红色/透明像素断言及 53 项全仓测试通过，真实 GPUI M2/WMO 和目录导出通过。完整多层材质、透明混合、BLP1 和 GPU shader 仍不等价。
- 追加真实 GPUI 11 个合成 MPQ 资源的旧静态预览/导出和合成现代骨骼动画 smoke，验证贴图改动不破坏旧资源与姿态控制。

- WDC3–5 非压缩稀疏变长记录接入 offset map、ID 重复表校验、内联字符串和 DBD 数值/关系/复制 ID。无匹配 DBD 时仅显示元数据，不将变长字节误解释为 raw 数值 CSV；角色/物品目录沿用类型化行访问。合成不等长记录、分号引用、复制 ID 与越界测试通过，累计 54 项 workspace 测试。WDC2 sparse、压缩/加密 sparse 与实际 ItemSparse 版本仍须验证。
- 12 个合成 MPQ 文件的真实 GPUI smoke 验证稀疏表必须导入 DBD，随后生成精确 CSV：两条不等长记录、带分号文本和负数。

- M2 geoset/WMO group 基础可见性选择：分页勾选、保留带贴图姿态预览与导出相同选择；全隐藏时禁止空导出。54 项全仓测试/Clippy；真实 GPUI 6 资源 M2/WMO 测试隐藏 WMO 一组，旋转后导出单三角形 STL，再恢复组。尚未实现角色定制规则、装备附着和 WMO doodad set 完整等价。
- M6 基础迁移达到可运行/可导出候选版本，真实版本等价和剩余功能仍在跟踪；自动开始 M7 包装、配置及发布验收，不删除 JS baseline。

## M7 当前进展

- 独立本地配置位于 LOCALAPPDATA/wow.export-rust/preferences.json，使用有界 JSON 读取和原子保存最近有效的本地安装目录、DBD 目录；显式点击打开最近目录，不自动访问源、持久化 TACT 密钥或覆盖标志。所有 smoke 禁用配置读写。55 项 workspace tests、fmt/check/Clippy 通过。
- Windows x64 便携式发布脚本 scripts/package-rust.ps1、docs/release.md 及 rust CI artifact 配置已准备：锁定 release、构建版本/提交、项目与依赖许可证文件、ZIP 及 SHA256；仍待实际 release 构建和压缩包启动验收，不发布或签名。
- Release 实际编译成功（15m15s，Rust 1.100.1，Windows x64）；本地候选包 target/dist/wow-export-rust-0.1.0-win-x64-50a4d404.zip，8,933,817 bytes，exe 19,109,888 bytes。ZIP SHA256 c98be324cbd44088b98d491a68635bbc2e2b938acbcfc26cc646723ac9cbb66e，exe SHA256 a3e6c40e9aa475dd45071c76b5cc7d64152cf247e6a48346ab56c1ec1d015b94，解压后校验一致。
- 包内 exe 实际运行 10 类合成 smoke：源选择、M2/WMO 贴图与组选择导出、内部及外部 AFID 骨骼动画、DB2 模型目录、安装清单、12 文件 MPQ 与稀疏 DB2、WDT/ADT 地图、BLP mip/批量重试、TACT 加密源，全部退出 0。55 项 workspace tests / Clippy 已通过。
- 归档收录 393 个依赖包的根许可证/notice 目录；14 个 Cargo 缓存包不含根许可证文本，已在 THIRD-PARTY.md 指名，外部分发须补齐审查。无任何真实客户端/Blender/UE 实机等价验证、签名或发布。
- M7 本地便携发布候选通过，保留后续完整功能、真实数据与外部分发验收；继续开发角色定制、装备及其他未迁移细节。

## M7 后续：功能等价补齐

- 角色按 ChrModel ID 读取本地匹配 DBD 的 ChrCustomizationOption、Choice、Element、Geoset；支持可选择的基础模型 geoset，保留来源 ID 和顺序，选中同组目标后同步 GPUI 预览/导出，循环到 Unchanged 恢复。依赖选项、材质、条件及外部 collection model、装备不自动猜测。56 项 workspace tests、Clippy 和 12 个合成 CASC 资源真实 GPUI 角色验收通过（两个不同选择、单三角形 STL、恢复）。真实版本尚未验证。

- 物品套装目录：复用物品外观／模型／材质 DB2 关联，通过 ItemSet 的成员 ID 聚合已知模型与纹理；搜索支持成员 ID，保留未知成员，提示仅浏览及独立模型导出，不声称装备附着或材质合成。56 项 workspace tests、Clippy 和实际 GPUI 11 个合成 CASC 资源 smoke 通过（成员、模型、纹理关联及 GLB）。真实版本仍待验收。

- 多语言第一阶段：Rust GPUI 内置英文和简体中文，界面语言独立于 CASC locale，使用现有偏好文件持久化，固定文案英文回退。来源／搜索／导航、目录、预览、主要导出与路径选择文本已接入；动态状态和具体错误仍需继续迁移。57 项 workspace tests、Clippy、实际 GPUI --smoke-source 两种语言实时切换和资源 locale 不变均通过。维护规则见 localization.md。

- 多语言第二阶段：编号占位符和 Notice 原始参数分离，模型／目录计数、角色／安装／地图信息、批量及单项导出结果在语言切换时重新渲染，固定错误翻译、原始底层诊断保留。58 项 workspace tests、fmt/check/Clippy 和实际 GPUI 纹理（批量失败重试与覆盖）、模型（OBJ/glTF/GLB/STL）、地图（边缘、OBJ/CSV/JSON）及语言切换通过。用户正在运行旧版调试 exe，Cargo 已编译新版中间产物但无法覆盖旧文件；用同一新版中间 exe 运行回归，未关闭用户程序。

- 多语言静态收尾：CDN 产品显示名称、媒体类型、MPQ 状态和旧版版本提示、预览上限提示完成翻译；删除过时的未迁移侧栏提示。58 项 tests、Clippy、实际 GPUI --smoke-source 语言即时切换及两个合成版本通过。原始资源名称、地区／产品 ID、底层诊断和导出数据不翻译。后续语言包可独立扩展；继续装备等原功能等价。

- NPC 装备几何：关联 CreatureDisplayInfo.ExtendedDisplayInfoID、NPCModelItemSlotDisplayInfo、ItemDisplayInfo.GeosetGroup，按原版槽位映射、胸甲优先和鞋部规则选择存在的几何组件，忽略无效槽位。GPUI 明确应用或恢复装备几何，提示会重置手动分组，尚未迁移附着模型、材质合成、头盔种族规则。59 项 workspace tests、Clippy、真实 GPUI 8 个合成 CASC 资源 smoke（选中并导出单三角形 STL、恢复）通过，未验证真实客户端。

- GPUI 布局优化首轮：移除空占空间的固定侧栏；独立来源页、紧凑顶部栏和全局状态/取消；资源工作区宽窗独立滚动双栏、窄窗资源/预览单面板切换（980px 阈值），折叠数据选项，当前资源高亮/长路径省略，模型/纹理/地图适配256px预览，保留中英文及所有业务。59 项测试、Clippy、实际 GPUI 720×520 ↔ 1040×680 自适应切换、模型/安装清单/地图/纹理完整合成回归通过。未完成截图级视觉验收；后续按用户反馈调整。见 ui-layout.md。

- CASC Listfile 自动加载：本地/远程 CASC 版本自动读取记忆路径、安装目录文本/二进制索引、三天缓存及原版已存在缓存；缺少或过期时使用原版公开 CSV 主站和镜像，解析后原子缓存，失败回退旧缓存，仍可数字 ID 浏览/自动重试/手动导入。MPQ 不受影响。60 项 tests、Clippy、正常 debug build，以及实际 GPUI 模型和 NPC 目录自动加载本地合成文件名回归通过；真实在线大文件下载未在合成 smoke 中执行。见 listfile.md。

- 原版 UI 复刻第一阶段：原 CSS 深灰/绿色主题、现有原版 logo 与三个来源 SVG、虚线本地/CDN/旧版MPQ卡片及独立版本选择，底部原版链接和商标说明，保留双语、自适应和后端操作。60 项测试、Clippy及实际 GPUI 来源返回/两个版本加载、宽窄窗口、自动Listfile、模型导出回归通过。继续原版导航和资源专用页面，未宣称像素等价。

- 原版图标导航第二阶段：按原 modules.js 注册顺序，复用原始 FA SVG，以绿色标识当前分类，提供鼠标提示、更多菜单（原始文件、安装清单）、真实角色/生物/物品/套装/装饰目录和按当前 locale 名称过滤的模型/纹理/地图/数据/文本/字体/音视频入口。模型过滤遵从原编号组与 LOD 排除规则；区域 Zones 仍明确未迁移。原资源 ID、未命名文件、筛选交集、源语言和导出行为保留，专用页面视觉细节及地图真实名称仍待。61 项 tests、Clippy、实际 GPUI 分类/搜索交集/恢复 Raw + 模型、NPC、安装清单回归均通过。

- [x] 原版目录自动加载匹配的 DBD 定义（本地优先、版本/layout 匹配、缓存、公开元数据源回退）；Data 页 manifest 自动识别已实现，专用数据表格与选择导出继续迁移。
- [x] TACT 自动加载：本地授权密钥、旧版缓存与原版公开元数据源，手动覆盖和恢复自动，合成加密 BLTE 实际验收。
