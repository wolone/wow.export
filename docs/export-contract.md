# 导出与数据兼容契约

## 1. 原始行为依据

- src/js/modules/tab_models.js → src/js/ui/model-viewer-utils.js → M2Exporter/WMOExporter → writers。
- src/js/modules/tab_maps.js → WDTLoader/ADTExporter → OBJ/MTL/PNG/CSV/JSON。
- src/js/casc/export-helper.js 管理输出路径、进度、失败和取消；src/default_config.jsonc 定义当前默认项。
- src/help_docs/KB006_HEIGHTMAPS.md、KB007_EXPORT_MAPS.md、KB010_ALPHA_MAP_SHADER.md 说明使用语义；addons/blender/io_scene_wowobj/import_wowobj.py 是场景导入兼容参照。

## 2. 输出类型与验收

| 输出 | 契约 |
| --- | --- |
| RAW | 保留原始文件内容与必要依赖；同源同版本可比较 SHA-256 |
| OBJ + MTL | 几何、三角索引、法线、UV、材质及纹理引用可读；允许体积/序列化差异 |
| glTF/GLB | 遵守格式验证、网格与材质、骨骼/动画/权重、贴图引用；不承诺所有 WoW shader 可无损映射 |
| STL | 可用三角网格；保持碰撞导出开关语义 |
| BLP 转换 | PNG 等原有可选格式；尺寸、mip、颜色与 alpha 语义一致 |
| DB 数据 | 字段、行、主键、值、空值和编码正确；原有 CSV/JSON/SQL 等按实际支持逐项验证 |
| 地图 | 地形网格、材质、遮罩、贴图、独立 M2/WMO、摆放 CSV 和液体 JSON |
| 预览输出 | 屏幕预览与 PNG/剪贴板行为在对应功能迁移时验收 |

GLTF 官方规范：https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html 。对 3D 产物优先解析比较结构，再进行 Blender/UE 手动导入验证。暂不增加 FBX 或 UE 专有依赖；新格式另立需求。

## 3. 地图数据

原 ADTExporter 以 root/tex/obj ADT 提取几何、纹理及对象。地形输出目前含 `adt_<tile>.obj`、`adt_<tile>.mtl`、`adt_<tile>_ModelPlacementInformation.csv`、`liquid_<tile>.json`（相关选项开启时）以及贴图等文件。保持 map/tile 唯一标识及相对引用。

摆放 CSV 当前字段（保留字段名、顺序和解释）：

~~~text
ModelFile,PositionX,PositionY,PositionZ,RotationX,RotationY,RotationZ,RotationW,ScaleFactor,ModelId,Type,FileDataID,DoodadSetIndexes,DoodadSetNames
~~~

M2、WMO、game object 的旋转表示不能仅凭列名假定为同一坐标约定，ScaleFactor 对部分原始模型由 scale/1024 得到；必须按原版类型和样本逐项校准。Rust 首先保持旧输出契约，同时内部明确轴向、左右手、角度/四元数、长度单位和旋转顺序。若增加面向 UE 的坐标元数据，采用版本化、可选 sidecar，不直接改变现有 CSV。WMO 内部 doodad set 与地图摆放关系必须保留。

### 高度图

- 现有 8/16 位灰度 PNG；32 位是 float32 字节编码为 RGBA，而非标准 32 位灰度 PNG。保持该约定或明示新格式。
- 多瓦片一次导出时先扫描全局 min/max，再共享归一化；平坦区域（range=0）必须可预测并测试；不得将每片单独归一化。
- 输出分辨率与采样方向、过滤、瓦片编号、边界连续性需与旧版对照。提高分辨率不创造更精细的原始地形信息。
- UE 使用优先验证 16 位高度图、实际 Landscape 尺寸与 Z scale；建议新增可选 manifest 保存原始高度 min/max、单位、tile index、方向，便于还原。该扩展尚未实现。
- 原配置默认 heightmapResolution=1024、heightmapBitDepth=16、customResolution=257。迁移须保留默认值，目标引擎的推荐值另列。

## 4. 任务与文件安全

保留 overwriteFiles、enableSharedChildren、地图 WMO/M2/集合/植被/液体/game object/洞等开关语义。路径规范化，防御绝对路径、..、Windows 保留名、大小写碰撞、非法字符及符号链接逃逸。配置决定是否替换已有文件；使用同目录临时文件、原子替换及失败清理。记录逐文件的成功、失败、跳过和取消；可重复执行，无重复对象导出；部分失败不得报告全成功。元数据如需修改必须加 schema version，并维护旧版消费者。

### M5 地图基础实现的磁盘合同

- 摆放 CSV 使用分号 **;** 分隔（表头顺序保持旧实现），字段内出现分号、双引号或换行时双引号包裹并重复双引号；WMO set index/name 列内部使用逗号。仅写已成功导出的相对模型路径；暂未解析 WMO set 名称/实际 doodad 内容，已知缺口。
- adt_x_y_height8.png、adt_x_y_height16.png、adt_x_y_height_float.png 每次批量共用高度范围，配套 JSON 记录 min/max/resolution/orientation，1024 分辨率；FloatRGBA 每像素为 little-endian f32 字节。CPU diffuse atlas 保持 TEX0 的 chunk 顺序，非 GPU shader baking。场景各文件原子提交；取消可能保留已完成的独立文件。
- --smoke-map <installation> <existing-empty-output-dir> 已用合成 CASC 验证 WDT 选择、共享范围相邻地块边缘、ADT 网格预览、OBJ/MTL/PNG/CSV/液体 JSON；真实 Blender/UE 导入和真实客户端差异未验证。
