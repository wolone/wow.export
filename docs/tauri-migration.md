# wow.export 迁移开发文档

## 目标与分支

在 `develop` 中逐步把 wow.export 从 NW.js / Vue 迁移到 Tauri 2 / Rust，并用 React + TypeScript、Vite 和 shadcn/ui 重做桌面工作区。新应用的前端依赖由 pnpm 管理，Rust 依赖由 Cargo 管理。迁移期间保留 `main` 和旧版发布流程；新应用暂放在 `desktop/`，不重排现有目录，也不把旧版的 Bun 构建改成 pnpm。

工作直接提交到 `develop`，不建 PR。提交信息使用英文前缀和英文描述，例如 `docs: add Tauri migration development guide`、`feat: add Tauri desktop shell`。迁移小步提交，失败时回退具体提交，不改写分支历史。

## 现有代码与迁移边界

| 现有入口 | 迁移时怎么处理 |
| --- | --- |
| [`src/app.js`](../src/app.js)：启动 Vue，直接调用 `nw.App`、`nw.Window`、Node 文件系统，并初始化 CASC 相关模块 | 只把用户操作和展示移到前端；用少量、用途明确的 Tauri 命令替代桌面 API，不为 WebView 注入 Node 权限。 |
| [`src/js/casc/`](../src/js/casc/)：本地入口 `casc-source-local.js` 通过 `version-config.js` 读取 `.build.info`，再经本地索引和 `blte-reader.js` 解析资源 | 以现有行为为参考；先接本地正式服，按实际调用链移植索引与 BLTE 读取。暂不重做完整 CDN、旧版 MPQ、密钥更新或 DB2。 |
| [`src/js/3D/`](../src/js/3D/) （`M2Loader.js`、`M2RendererGL.js`、`M2Exporter.js`、`GLTFWriter.js`） | 优先复用与 NW.js 无关的渲染逻辑；先用一个静态带贴图的 M2 验证预览与 glTF 输出。Blender 导入和结果对比以实际文件为准。 |
| [`build.json`](../build.json) 和 [`node_addons/mmap/`](../node_addons/mmap/) | 旧发布链保持原样。Rust 先用受限文件读取，只有测到实际瓶颈才引入内存映射。Tauri 安装包、签名和更新单独验收。 |

## 新应用约定

- **前端**维护选择状态、缩略图、模型预览和进度。界面与错误文案统一维护在 [`desktop/src/i18n.ts`](../desktop/src/i18n.ts)，首批内置英文和简体中文。语言由用户选择、保存在本地，未知语言回退到英文；新增语言时字典必须满足相同的文案和错误键，`pnpm build` 会检查。Rust 返回稳定错误码，不返回界面文案；界面语言与游戏资源语言分别处理。大列表只取得当前页或筛选结果。原始归档不通过 JSON 传入 WebView。
- **Rust**负责选择目录后的校验、资源定位、二进制读取与导出写盘。目录由用户通过系统对话框选择；游戏安装只读，导出到另选目录。限制读取范围，拒绝越界偏移或路径；输入不完整、版本不支持和数据损坏应分别报错。
- 大资源后续按需使用二进制响应或受限的资源读取方式；只有出现长任务时才引入可取消的后台任务和进度通知。先不建多 crate 工作区，也不增加运行时 sidecar。
- 只把自制的小型样本提交到仓库。真实客户端文件本地验证，不提交游戏资源、个人路径、缓存或本地配置。

## 迁移顺序与验收

1. **桌面骨架与安装目录检查。** 在 `desktop/` 创建 Tauri 应用，接入 Vite、shadcn/ui 和 pnpm，完成中英文切换及系统目录选择。Rust 能区分本地安装根目录、缺少安装标记的目录和不可读取的目录；不把通过目录检查等同于 CASC 已可用。先用 Windows WebView2 作为首个桌面验收目标。
2. **本地资源读通。** 从已验证的正式服安装按一个已知 FileDataID 读取一个 M2 及其贴图，明确仅支持首个样本所需的本地读取路径。对照旧版记录客户端构建号、资源 ID、解码后字节长度和校验和；缺档和损坏数据返回可定位的错误。
3. **M2 → 预览 → glTF。** 用同一样本在新旧版本中导出并导入 Blender，对比几何、材质贴图、朝向和比例；记录输入、耗时及峰值内存。不要求输出文件逐字节一致。动画、WMO、地图和批量导出后续逐项验收。
4. **扩展兼容性和分发。** 再处理其他客户端类型、远程 CDN、安装包、签名与更新。支持 macOS/Linux 前分别验证 WebKit 的预览表现；独立验证安装与卸载不会覆盖或移除旧版数据。

## 本地 CASC 检查器

选择安装根目录后，填写一个已知的正式服 M2 FileDataID，再选择游戏资源语言。游戏资源语言（enUS / zhCN）与界面语言各自设置。检查器根据活动的 `wow` 构建，沿 `.build.info` → 构建配置 → 本地 `.idx` / `data.*` → Encoding / TSFM Root → M2 的顺序读取。它检查 MD21 容器，从 TXID 中取第一项非零 FileDataID 读取 BLP2，并显示资源 ID、解码后字节数与 MD5。贴图缺失或不支持时仍报告已读出的模型和具体错误。

当前只支持完全存在于本地的资源、现代 TSFM Root 和 BLTE 原始/压缩块。CASC 内容、编码头和有校验值的数据块按归档格式核对 MD5。不使用 CDN、缓存回退、加密密钥列表或自动查找模型名称；不会写入游戏目录，也不会通过 IPC 返回整个原始模型或贴图。

**Windows 实机对照：** 用旧版查出一个确定在本地且有 TXID 贴图的正式服 M2，记录客户端构建、FileDataID 和资源语言。新版输入同一 ID，用旧版解码后的原始 M2 和 BLP 对比大小与 MD5。分别测试成功、错误 ID，以及本地缺少贴图时保留模型结果的路径。仓库的测试使用自制模拟归档，不替代实机对照。

## 独立预览本地 BLP2 贴图

选择正式服安装目录和游戏资源语言后，在「本地 BLP2 贴图」中输入贴图自身的 FileDataID，例如模型检查结果里的贴图 ID。无需加载模型、SKIN 或名称索引；只读取本地 CASC，不会联网。棋盘底显示透明区域，尺寸为实际解码的 mip 层。沿用模型贴图的 BLP2 解码器和 1024×1024 的预览上限。点「导出 PNG」可把当前解码层写为带透明通道的 PNG，棋盘底不会写入。默认文件名为 `wow-texture-<FileDataID>.png`，不覆盖文件，也不写入游戏目录。

## 离线模型和贴图名称查找

在「按名称查找模型或贴图」导入 [wowdev 的社区 listfile CSV](https://github.com/wowdev/wow-listfile/releases/latest)，可选普通版或保留大小写版，也可使用自己准备的 UTF-8 `FileDataID;路径` 文本。索引只留在当前会话的内存里，应用不会自动下载、上传或修改它。保留 `.m2` 和 `.blp`，先选择资源类型，再按名称或路径片段搜索时不区分大小写、兼容正反斜杠；纯数字按完整 FileDataID 查找。显示前 50 条结果，选择 M2 结果会读取模型；选择 BLP 结果会将其 FileDataID 填入并聚焦到贴图预览入口。仍可直接输入 FileDataID。

名称索引本身不是本地安装清单。选好客户端后，点击「检查本地索引」，就能给当前页最多 50 条结果加状态。应用按所选资源语言批量扫过 Root、Encoding 与本地归档索引，只检查归档文件和字节范围；不解码 M2 或 BLP，不检查模型引用的贴图，也不会触发下载。

- **本地索引命中**：归档索引和对应文件范围都存在；仍可能因加密、损坏或格式不支持而读不开。
- **本地归档缺失**：Root 有记录，但当前客户端找不到可用的 Encoding/本地索引或归档范围。
- **当前构建或语言无记录**：当前 Root 筛选下没有此 ID，换构建或资源语言可能有记录。

更换安装目录或资源语言后需重新检查。支持 UTF-8（可带 BOM），单个索引不超过 256 MiB，单行不超过 16 KiB，最多载入 150 万条 M2 和 BLP，内存中的路径数据最多 128 MiB。换索引失败或取消选择不会丢失原有索引。

## 静态模型与基础贴图预览

本地模型检查成功后，点「预览模型」。Rust 从 M2 的 SFID 读取主 SKIN，重映射三角索引并沿用旧版的 `(x, z, -y)` 坐标和法线变换。每个网格用 SKIN 的基础纹理单元，经 M2 的 texture lookup 与 TXID 找到自己的本地贴图。支持单贴图、不透明或透明裁切的基础材质、两组 UV、贴图环绕及不受光照标记。

BLP2 支持调色板、BGRA 与 DXT1/3/5。选择不超过 1024×1024 的首个可用 mip 层；每次预览最多尝试 32 张不同贴图，解码像素合计不超过 32 MiB。Rust 只传有上限的二进制网格及 RGBA 像素，前端按需加载 Three.js。贴图不在本地、格式或材质不支持、或达到上限时，对应网格用默认材质并计入页面的回退数量。不会把第一张贴图胡乱套给所有网格。

多网格模型可在「模型部件」中按主 SKIN 的 geoset ID 显示或隐藏。同一 ID 的网格一起切换，至少保留一个；GLB 导出只包含当前勾选的部件。

仍未覆盖多层混合、运行时替换贴图、骨骼和动画或 LOD 切换。Windows 实机对照时，以同一 FileDataID、资源语言和主 SKIN 检查轮廓、材质分配、UV 和透明边缘；合成双网格样本不替代此项。

## 导出静态 glTF（GLB）

读取本地 M2 并加载预览后，点「导出 GLB」。应用将当前可预览的静态几何、法线、UV、基础材质及对应 PNG 贴图写入一个 glTF 2.0 二进制文件。不支持的网格仍使用预览中的默认材质。导出复用预览网格数据，但不会保存预览相机、灯光、居中或缩放；模型保留旧版坐标变换后的比例与朝向。导出不依赖 WebGL，窗口不能渲染时也可保存已经读取的模型。

由系统保存对话框选择本地目标，默认名为 `wow-model-<FileDataID>.glb`。Rust 检查 GLB 容器和 64 MiB 上限，通过同目录临时文件写入，不覆盖现有文件，不向游戏安装目录写入。取消对话框不写文件。

**Blender 对照：** 使用 Blender 的 glTF 2.0 导入打开 GLB，核对几何、比例、材质槽及嵌入贴图；对比同一真实客户端和 FileDataID 的旧版导出。合成双网格样本验证两个嵌入贴图、透明裁切，以及一个材质回退时仍可导入。未添加动画、骨骼、透明混合或完整材质还原。

## 开发与测试

使用 Node.js 24+ 和 `desktop/package.json` 固定的 pnpm 版本，在 `desktop/` 中运行：

```sh
pnpm install --frozen-lockfile
pnpm build
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri dev
```

首次环境安装参见 [Tauri 系统依赖](https://v2.tauri.app/start/prerequisites/)、[Vite 接入](https://v2.tauri.app/start/frontend/vite/) 与 [shadcn/ui 的 Vite 配置](https://ui.shadcn.com/docs/installation/vite)。从 Windows 启动时需要 WebView2、Rust 和 Visual Studio C++ Build Tools；Linux 的本地窗口验证需要 WebKitGTK 等依赖。

每次提交记录实际验证范围。前端构建通过不代表 Rust 或桌面应用通过；只跑合成样本也不代表真实游戏安装可用。首个 Windows 验收用合法本地客户端，手动覆盖取消选择、无效目录和有效目录，然后再进入资源读取里程碑。
