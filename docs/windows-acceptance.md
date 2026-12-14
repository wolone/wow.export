# Windows 实机验收：本地 M2 → GLB

这份清单用于在有正式服客户端的 Windows x64 电脑上，把 Tauri 预览版与旧版 wow.export 对照。CI 及合成样本通过不能代替此项验收。

## 1. 准备

- 记录 Windows 版本、正式服的构建号、旧版版本、新版提交、游戏资源语言，以及一个已知的 M2 FileDataID。选本地已有主 SKIN 和至少一张 BLP2 的简单静态道具或怪物模型，暂不选需要装备、动画、角色换装或多层混合的模型。
- 官方旧版用相同的**本地正式服**、相同构建及游戏资源语言。对照时用第一份 SKIN、静止姿态和相同的 geoset；在新版展开「模型部件」，按 SKIN 的 geoset ID 对齐旧版勾选。默认勾选不同会导致三角面数和轮廓不同。不要用远程读取成功来判断本地资源已就绪。
- 试用机需要 Windows x64 和 WebView2 Runtime。如果本机没有 WebView2，从微软安装 [WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。自行从源码构建还需 Node.js 24+、`desktop/package.json` 固定的 pnpm、Rust MSVC 与 C++ Build Tools。

### 获取 Windows 试用构建

从 [Windows desktop preview 工作流](https://github.com/wolone/wow.export/actions/workflows/desktop-preview.yml) 打开对应 `develop` 提交的成功运行，下载 `wow-export-windows-x64-preview`，解压后运行 `wow-export-desktop.exe`。ZIP 内的 `SHA256SUMS.txt` 可与 `Get-FileHash .\wow-export-desktop.exe -Algorithm SHA256` 对照。这是未签名的独立试用程序，不是安装包或正式发布；需要 Windows x64 和 WebView2。

如果 Actions 没有可下载产物，可在 Windows 上运行：

```powershell
cd desktop
pnpm install --frozen-lockfile
node ./node_modules/@tauri-apps/cli/tauri.js build --target x86_64-pc-windows-msvc --ci --no-bundle -- --locked
```

可执行文件位于 `desktop/src-tauri/target/x86_64-pc-windows-msvc/release/wow-export-desktop.exe`（相对仓库根目录）。CI 负责原生构建和 Rust 测试，不会启动真实游戏客户端、验证 WebView2 窗口或填写下面的实机结果。

## 2. 逐项检查

1. **目录与版本。** 打开新版，切到简体中文，选含 `.build.info` 和 `Data/data` 的安装根目录。确认正式服版本一致，不选 `_retail_` 子目录。分别验证取消选择、错误目录、正确目录。
2. **预览。** 输入同一 FileDataID，点「读取模型」与「预览模型」。也可先导入本地社区名称索引，确认点击搜索结果时读取的是同一个 FileDataID。可用「检查本地索引」区分本地索引命中、归档缺失或当前资源语言无记录，但命中不能代替读取验证。核对轮廓、朝向、网格与贴图的对应关系、UV 和透明裁切。检查旋转、缩放和重置视角。如果模型有多个网格组，取消勾选一个，确认它在预览和随后导出的 GLB 中都消失，再点「显示所有部件」恢复。若有网格回退，记录回退数量；先确认这是缺本地贴图，还是尚未支持的材质。
3. **保存。** 在游戏目录之外准备空文件夹。在新版点「导出 GLB」，验证取消不会写文件，保存产生可打开的单个 `.glb`，再次选同名文件不会覆盖。旧版导出 glTF 后保留它生成的 `.gltf`、`.bin` 和贴图目录，不要移动单个文件。
4. **Blender 对照。** 分别导入两份文件，检查正面、侧面、上下方向、比例、UV 和材质。选用相同的 Blender 色彩管理，不必要求预览光照逐像素相同。预览版贴图可能使用不超过 1024×1024 的 mip 层；这与贴图被分配到错误的网格是两回事。

**独立贴图预览（可选）。** 用上一步记录的贴图 FileDataID（不是模型 ID）打开「本地 BLP2 贴图」，也可在名称索引选择「BLP 贴图」搜索并填入 ID。核对图样和透明度。点「导出 PNG」，先取消，再保存到游戏目录外；核对尺寸、透明通道，并确认同名文件不被覆盖。切换游戏资源语言后，旧贴图应清空。输入模型 ID 应提示它不是 BLP2。

## 3. 辅助对照脚本

在仓库根目录运行，路径改为刚才保存的实际文件。将 `blender` 替换为本机 `blender.exe` 的完整路径（如未加入 PATH）。

```powershell
blender -b --factory-startup --python-exit-code 1 --python desktop/tools/compare_exports.py -- old/model.gltf new/model.glb --report comparison.json
```

报告列出面数、Blender 世界坐标下的 XYZ 范围、材质与贴图信息，并比较量化后的三角形位置和绕序。摘要忽略三角形顺序和每个三角形的起点，并保留世界方位与绕序；如果旋转后几何完全重合，仍需人工判断。浮点舍入边界、三角剖分或 geoset 差异都可能使摘要不同；仍需看模型。默认在有差异时正常输出报告；已知几何应完全一致的回归样本可加 `--strict-geometry`，让错误退出。报告不会覆盖已有文件。

反馈时用这个格式即可，不需要上传游戏归档或原始素材：

```text
Windows / WebView2:
正式服构建 / 资源语言 / FileDataID:
旧版版本 / 新版提交:
目录 / 预览 / 保存 / Blender: 通过或失败
回退网格数量：
第一个不一致现象：
```
