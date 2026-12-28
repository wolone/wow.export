# 功能迁移与源码映射

## 基线

源代码位于 `src/js/`，以下路径均相对于仓库根目录。M1 已完成应用基础窗口及本地 .build.info 的产品/版本读取；其他功能仍未迁移，CASC archive 未加载。迁移后以自动测试、真实样本对照和手动场景验证更新状态，部分实现不算功能等价。

| 能力 | JS 基线路径 | Rust 目标 | 阶段 |
| --- | --- | --- | --- |
| 应用启动、源选择、配置 | src/app.js、src/js/core.js、modules.js、config.js、modules/screen_source_select.js、screen_settings.js | app/core | M1-M2 |
| 本地 CASC | src/js/casc/casc-source-local.js、casc-source.js、blte-reader.js | storage/casc | M2 |
| CDN、安装版本、TACT、缓存 | src/js/casc/casc-source-remote.js、cdn-resolver.js、build-cache.js、version-config.js、tact-keys.js | storage/casc | M2 |
| 旧 MPQ | src/js/mpq/mpq.js、mpq-install.js、bzip2.js、pkware.js、huffman.js | storage/mpq | M6 |
| listfile、FDID 搜索 | src/js/casc/listfile.js、modules/tab_raw.js | storage/app | M2 |
| BLP/DXT、纹理输出 | src/js/casc/blp.js、3D/loaders/DXTDecoder.js、ui/texture-exporter.js、png-writer.js | formats/export | M3 |
| M2/SKIN/SKEL/ANIM/骨骼 | src/js/3D/loaders/M2Loader.js、SKELLoader.js、ANIMLoader.js、3D/Skin.js | formats | M4 |
| WMO/子组/装饰集合 | src/js/3D/loaders/WMOLoader.js、3D/exporters/WMOExporter.js | formats/export | M4 |
| M3、旧版 M2/WMO/MDX | src/js/3D/loaders/M3Loader.js、M2LegacyLoader.js、WMOLegacyLoader.js、MDXLoader.js | formats/render/export | M6 |
| 模型查看与格式导出 | src/js/modules/tab_models.js、ui/model-viewer-utils.js、3D/exporters/M2Exporter.js、3D/writers/ | app/render/export | M4 |
| 地形、地图、区域 | src/js/modules/tab_maps.js、tab_zones.js、3D/loaders/ADTLoader.js、WDTLoader.js、3D/exporters/ADTExporter.js | formats/export/app | M5 |
| 地图与场景预览 | src/js/map-viewer/、3D/renderers/、3D/gl/、src/shaders/ | render/app | M5 |
| 角色/NPC/物品/套装/装饰 | src/js/modules/tab_characters.js、tab_creatures.js、tab_items.js、tab_item_sets.js、tab_decor.js、3D/exporters/CharacterExporter.js、db/caches/ | formats/export/app/render | M6 |
| DB2/DBC/DBD 表浏览 | src/js/db/WDCReader.js、DBCReader.js、DBDParser.js、casc/db2.js、dbd-manifest.js、modules/tab_data.js | formats/app/export | M6 |
| 音频/视频/字体/文本 | src/js/modules/tab_audio.js、tab_videos.js、tab_fonts.js、tab_text.js、casc/vp9-avi-demuxer.js | formats/app/export | M6 |
| 安装清单、原始文件 | src/js/modules/tab_install.js、tab_raw.js、casc/install-manifest.js | storage/app/export | M6 |
| Blender 插件、更新、打包、帮助 | addons/blender/io_scene_wowobj/、src/js/modules/tab_blender.js、src/help_docs/、installer/、updater/、build.js | app/release | M7 |

## 迁移策略

1. 使用旧代码和帮助作为规范，先记录输入、输出、错误和配置行为，不机械翻译。
2. 每条纵向链路先实现最小可用案例（读取→解析→预览/导出），再扩展子格式、游戏版本、设置。
3. 现代 CASC 本地读取优先，远程 fallback 次之；老 MPQ 和模型兼容作为单独里程碑。
4. 以旧 exporter 文件树、模型顶点/材质/动画、地图摆放元数据比对结果。二进制不要求字节相同（容器排序与压缩实现可不同），语义必须相同或记录认可的差异。
5. 保持源文件只读；样本由用户合规安装或合成数据提供，不在仓库提交受保护的原始资产、音视频或密钥。禁止使用远程资源作为默认测试的前提。

## 功能等价的具体检查

- 同一 build/locale 的有效资源 ID 列表、名称映射、原始字节校验和一致；缺失、部分解密和错误路径有清晰提示。
- 同一预览选择能导出相同 geoset、皮肤、WMO group/doodad set、纹理和子资源。
- 导出路径、覆写/共享子资源、取消/进度和部分失败策略与旧功能可比。
- 地图瓦片坐标、洞、液体、模型摆放、统一高度范围、遮罩能支撑 Blender 或 UE 的后续导入。
- 旧版本兼容以独立样本矩阵验证，不因当前客户端可加载而视为全部完成。
