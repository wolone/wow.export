//! Interface language is independent of CASC resource locale.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    English,
    Chinese,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Chinese];

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh-CN",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Chinese => "简体中文",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "zh-CN" => Self::Chinese,
            _ => Self::English,
        }
    }

    pub fn text(self, english: &str) -> &str {
        if self == Self::English {
            return english;
        }
        match english {
            "Settings" => "设置",
            "Export Directory" => "导出目录",
            "Batch exports use the configured directory; single-file dialogs start there." => {
                "批量导出使用已配置目录；单文件导出对话框默认打开该目录。"
            }
            "Use default directory" => "使用默认目录",
            "☑ Export collision OBJ" => "☑ 导出碰撞网格 OBJ",
            "☐ Export collision OBJ" => "☐ 导出碰撞网格 OBJ",
            "Collision file already exists" => "碰撞文件已存在",
            "Exported {0} and collision OBJ | Missing textures: {1} | Missing/unsupported animation tracks: {2}" => {
                "已导出 {0} 和碰撞 OBJ | 缺失纹理：{1} | 缺失/不支持的动画轨道：{2}"
            }
            "Exported {0} | Collision mesh unavailable | Missing textures: {1} | Missing/unsupported animation tracks: {2}" => {
                "已导出 {0} | 碰撞网格不可用 | 缺失纹理：{1} | 缺失/不支持的动画轨道：{2}"
            }
            "Texture export format" => "纹理导出格式",
            "Split WMO Groups" => "按组拆分 WMO",
            "Exported {0} WMO groups | Directory: {1} | Missing textures: {2}" => {
                "已导出 {0} 个 WMO 组 | 目录：{1} | 缺失纹理：{2}"
            }
            "Export raw WMO groups" => "导出原始 WMO 组",
            "Export raw WMO doodads" => "导出原始 WMO 子模型",
            "Legacy model archive filename unavailable" => "旧版模型缺少原始归档文件名",
            "Export raw skins" => "导出原始皮肤文件",
            "Export raw skeleton" => "导出原始骨架文件",
            "Export raw bones" => "导出原始骨骼文件",
            "Export raw animations" => "导出原始动画文件",
            "Exported {0} | Raw dependencies: {1} | Missing: {2}" => {
                "已导出 {0} | 原始依赖：{1} | 缺失：{2}"
            }
            "Model export format" => "模型导出格式",
            "Export model textures" => "导出模型纹理",
            "Export texture alpha" => "导出纹理 Alpha",
            "Export animations" => "导出动画",
            "Apply pose" => "应用当前姿态",
            "Current animation pose cannot be applied; disable Apply pose to export bind geometry" => {
                "当前动画姿态无法应用；关闭应用姿态以导出绑定几何体"
            }
            "Export safety" => "导出安全",
            "Overwrite and destructive SQL options reset to off at startup." => {
                "覆盖文件及删除重建表 SQL 选项在启动时均默认关闭。"
            }
            "☑ Overwrite files" => "☑ 覆盖文件",
            "☐ Overwrite files" => "☐ 覆盖文件",
            "Export path is not a directory" => "导出路径不是目录",
            "Help" => "帮助",
            "View Recent Changes" => "查看最近更新",
            "Changelog" => "更新日志",
            "Search help articles" => "搜索帮助文章",
            "Rust quick start" => "Rust 快速开始",
            "Go Back" => "返回",
            "Original JavaScript reference; some steps differ in the Rust version." => {
                "原 JavaScript 参考资料，部分操作在 Rust 版本中有所不同。"
            }
            "Language" => "界面语言",
            "Source" => "资源来源",
            "Choose a source" => "选择资源来源",
            "Models · Maps · Textures" => "模型 · 地图 · 纹理",
            "Browse local installations or public Battle.net CDN." => {
                "浏览本地安装目录或公开的 Battle.net CDN。"
            }
            "Open local installation" => "打开本地安装",
            "Open local installation (Ctrl+O)" => "打开本地安装（Ctrl+O）",
            "Cancel loading" => "取消加载",
            "Cancel" => "取消",
            "Import TACT keys" => "导入 TACT 密钥",
            "Import local TACT keys" => "导入本地 TACT 密钥",
            "Select World of Warcraft installation" => "选择魔兽世界安装目录",
            "No local keys" => "未导入本地密钥",
            "Recent installation:" => "最近使用的安装目录：",
            "Select an installation to begin" => "请选择安装目录",
            "Reading source or resource metadata…" => "正在读取来源或资源元数据…",
            "CASC resource catalog loaded" => "CASC 资源目录已加载",
            "Build metadata loaded — Choose a build to read archives" => {
                "版本元数据已加载，请选择版本读取资源档案"
            }
            "Hide CDN options" => "隐藏 CDN 选项",
            "Remote Battle.net CDN" => "远程 Battle.net CDN",
            "Load selected CDN build" => "加载所选 CDN 版本",
            "Downloads build metadata; game resources are requested only on inspection." => {
                "仅下载版本元数据；查看资源时才请求对应游戏文件。"
            }
            "Next clip" => "下一段动画",
            "Pause" => "暂停",
            "Play" => "播放",
            "Bind pose" => "绑定姿势",
            "Load AFID tracks" => "加载 AFID 动画轨道",
            "Rotate -" => "向左旋转",
            "Rotate +" => "向右旋转",
            "Zoom -" => "缩小",
            "Zoom +" => "放大",
            "Reset" => "重置",
            "Select model export directory" => "选择模型导出目录",
            "Select export directory" => "选择导出目录",
            "Select page" => "选择本页",
            "☑ Include DROP/CREATE TABLE" => "☑ 包含 DROP/CREATE TABLE",
            "☐ Include DROP/CREATE TABLE" => "☐ 包含 DROP/CREATE TABLE",
            "Running this SQL replaces the existing table." => "执行此 SQL 会替换现有表。",
            "Selected zones {0}" => "已选区域 {0}",
            "Export selected zones" => "导出所选区域",
            "Select zone export directory" => "选择区域导出目录",
            "Selected records {0}" => "已选记录 {0}",
            "Data selection limit reached (8192 rows or 16 MiB)" => {
                "已达到记录选择上限（8192 行或 16 MiB）"
            }
            "Clear selection" => "清除选择",
            "Batch RAW" => "批量 RAW",
            "Batch PNG" => "批量 PNG",
            "Batch WebP" => "批量 WebP",
            "Overwrite ON" => "允许覆盖",
            "No overwrite" => "不覆盖",
            "Export RAW" => "导出 RAW",
            "Open with Windows viewer" => "使用 Windows 查看器打开",
            "Import DBD" => "导入 DBD",
            "Glyphs" => "字形",
            "Show All" => "显示全部",
            "Minimaps {0}/{1} loaded | {2} unavailable" => "小地图已加载 {0}/{1} | 不可用 {2}",
            "Load more minimaps" => "加载更多小地图",
            "Export Selected Map PNG" => "导出选区地图 PNG",
            "Exported map PNG ({0} tiles) | Missing {1}" => {
                "已导出地图 PNG（{0} 个地块） | 缺失 {1}"
            }
            "Export Selected Minimap Tiles" => "导出选中小地图地块",
            "Select minimap export directory" => "选择小地图导出目录",
            "Exported {0} minimaps | Failed {1}" => "已导出 {0} 个小地图 | 失败 {1}",
            "Map Display" => "地图显示",
            "Available tile" => "可用地块",
            "Selected tile" => "已选地块",
            "Tile without FileDataID" => "缺少 FileDataID 的地块",
            "Map metadata unavailable; showing named WDT files." => {
                "地图元数据不可用；显示已命名的 WDT 文件。"
            }
            "Show Grid" => "显示网格",
            "Show Wireframe" => "显示线框",
            "Show Bones" => "显示骨骼",
            "Show Textures" => "显示贴图",
            "Show Background" => "显示背景",
            "Camera and model groups" => "相机与模型分组",
            "Close Preview" => "关闭预览",
            "Export texture PNG" => "导出纹理 PNG",
            "Clear preview text" => "清空预览文字",
            "Native font preview unavailable; raw export remains available." => {
                "无法原生预览该字体；仍可导出原始文件。"
            }
            "Font exceeds preview size limit" => "字体超过预览大小限制",
            "Font preview registration limit reached" => "字体预览注册已达上限",
            "Font family already registered; use raw export or the system viewer" => {
                "字体名称已被注册；请导出原始文件或使用系统查看器"
            }
            "Copy to Clipboard" => "复制到剪贴板",
            "Export Selected" => "导出选中项",
            "Page {0} / {1}" => "第 {0} / {1} 页",
            "Text preview requires valid UTF-8 up to 1 MiB; raw export remains available." => {
                "文本预览支持不超过 1 MiB 的有效 UTF-8；仍可导出原始文件。"
            }
            "Copy text" => "复制文本",
            "Mip -" => "上一 Mip",
            "Atlas Regions" => "图集区域",
            "Export Atlas Regions" => "导出图集区域",
            "Select atlas export directory" => "选择图集导出目录",
            "Exported {0} atlas regions" => "已导出 {0} 个图集区域",
            "Load a CASC listfile before viewing atlas regions" => {
                "查看图集区域前请加载 CASC Listfile"
            }
            "Mip +" => "下一 Mip",
            "Back to sources" => "返回资源来源",
            "Game data locale" => "游戏资源语言",
            "Text listfile" => "文本 Listfile",
            "Binary folder" => "二进制目录",
            "No names loaded" => "尚未加载名称",
            "Filter by FileDataID or path" => "按 FileDataID 或路径筛选",
            "Search" => "搜索",
            "Type/paste ID or path, press Enter" => "输入或粘贴 ID / 路径，按回车",
            "Clear" => "清除",
            "Previous" => "上一页",
            "Next" => "下一页",
            "Page" => "页",
            "Change DBD folder" => "更改 DBD 目录",
            "Close catalog" => "关闭目录",
            "Characters" => "角色",
            "Creatures / NPCs" => "生物 / NPC",
            "Items" => "物品",
            "Item sets" => "物品套装",
            "Decor" => "装饰",
            "Generated skin type {0}" => "生成的皮肤类型 {0}",
            "Next Skin" => "下一外观",
            "Shoulder (L)" => "左肩",
            "Choose item" => "选择物品",
            "Empty" => "空",
            "Items {0}/{1}" => "物品 {0}/{1}",
            "Search equipment" => "搜索装备",
            "Shoulder (R)" => "右肩",
            "Character equipment" => "角色装备",
            "Neck" => "颈部",
            "Clear equipment" => "清空装备",
            "Remove Item" => "移除物品",
            "Load character customization options" => "加载角色自定义选项",
            "Selected choices update model groups, textures and supported body models while keeping equipment." => {
                "所选选项更新模型组、纹理及支持的身体模型，同时保留装备。"
            }
            "Conditional model: {0}" => "条件模型：{0}",
            "Doodad sets {0}/{1}" => "附属模型组 {0}/{1}",
            "Global WMO: {0}" => "全局 WMO：{0}",
            "Export Global WMO" => "导出全局 WMO",
            "Export WMO Minimap" => "导出 WMO 小地图",
            "Include ADT M2" => "包含 ADT M2",
            "Include ADT WMO" => "包含 ADT WMO",
            "Include terrain holes" => "保留地形穴洞",
            "Include liquid JSON" => "包含液体 JSON",
            "Export child M2 collision OBJ" => "导出子 M2 碰撞 OBJ",
            "Include GameObjects" => "包含数据库场景物件",
            "Game objects require a resolved Map DB2 ID and Listfile" => {
                "数据库场景物件需要已解析的 Map DB2 ID 和 Listfile"
            }
            "Terrain texture quality" => "地形纹理质量",
            "Alpha Maps (combined)" => "Alpha Maps（整图合并）",
            "Alpha Maps" => "Alpha 权重图",
            "Heightmap resolution" => "高度图分辨率",
            "None (geometry)" => "无纹理（几何）",
            "Minimap (512)" => "小地图（512）",
            "ADT LoD (1k)" => "ADT LoD（1K）",
            "Low (1k shaded CPU)" => "低（1K CPU 着色）",
            "Medium (4k CPU)" => "中等（4K CPU）",
            "High (8k split CPU)" => "高（8K CPU 分块，较慢）",
            "Ultra (16k split CPU)" => "极高（16K CPU 分块，很慢）",
            "Export RAW tile files" => "导出地形原始分块文件",
            "Exported {0} tiles | Unavailable or skipped files: {1}" => {
                "已导出 {0} 个瓦片 | 不可用或跳过的文件：{1}"
            }
            "WMO minimap blocks: {0}/{1}" => "WMO 小地图分块：{0}/{1}",
            "Export WMO scene (OBJ + CSV)" => "导出 WMO 场景（OBJ + CSV）",
            "Exported {0} | Models: {1} | Placements: {2} | Skipped: {3} | Missing textures/collision: {4}" => {
                "已导出 {0} | 模型：{1} | 实例：{2} | 跳过：{3} | 缺少纹理/碰撞：{4}"
            }
            "{0} {1} ({2} instances)" => "{0} {1}（{2} 个实例）",
            "Select local WoWDBDefs directory" => "选择本地 WoWDBDefs 目录",
            "Select matching local DBD schema" => "选择匹配的本地 DBD 定义",
            "Export install files to directory" => "选择安装文件导出目录",
            "Load CASC install manifest" => "加载 CASC 安装清单",
            "Export selected RAW" => "导出所选 RAW",
            "Close" => "关闭",
            "Back to WDT" => "返回 WDT",
            "Export scene OBJ" => "导出场景 OBJ",
            "Height PNG 8-bit" => "8 位 PNG 高度图",
            "Height PNG 16-bit" => "16 位 PNG 高度图",
            "Height FloatRGBA" => "FloatRGBA 高度图",
            "Select terrain export directory" => "选择地形导出目录",
            "Unchanged" => "保持原状",
            "MPQ files" => "MPQ 文件",
            "MPQ catalog index" => "MPQ 目录索引",
            "Install catalog index" => "安装清单索引",
            "Verified FileDataID" => "已验证 FileDataID",
            "Selected" => "已选择",
            "No local keys imported" => "未导入本地密钥",
            "Bounded preview" => "受限预览",
            "Model" => "模型",
            "Texture" => "纹理",
            "Options" => "选项",
            "Group" => "分组",
            "Tag" => "标签",
            "Item set browsing only: equipment attachment and texture composition are not applied" => {
                "仅浏览物品套装：不应用装备附着与纹理合成"
            }
            "WebP lossless" => "WebP 无损",
            "Selected build has no Build Key in .build.info" => {
                "所选版本的 .build.info 缺少 Build Key"
            }
            "Select at least one model group to export" => "请选择至少一个模型分组进行导出",
            "Exporting selected resources..." => "正在导出所选资源…",
            "No directory selected; nothing exported" => "未选择目录，未导出任何文件",
            "MPQ uses its own named file catalog" => "MPQ 使用独立的文件名目录",
            "Cancelling after current resource..." => "正在取消；当前资源处理完毕后停止…",
            "Modern DB2 catalogs require a CASC build" => "现代 DB2 目录需要 CASC 版本",
            "Import the CASC listfile before loading game catalogs" => {
                "请先导入 CASC Listfile，再加载游戏目录"
            }
            "Load a character catalog with local DBD definitions first" => {
                "请先使用本地 DBD 定义加载角色目录"
            }
            "Select one or more WDT tiles with FileDataIDs" => {
                "请选择一个或多个具有 FileDataID 的 WDT 地块"
            }
            "Requested Windows default viewer" => "已请求 Windows 默认查看器打开资源",
            "Open binary listfile folder" => "打开二进制 Listfile 目录",
            "Open FileDataID;path text listfile" => "打开 FileDataID;path 文本 Listfile",
            "All tags" => "所有标签",
            "Unnamed" => "未命名",
            "Model {0}" => "模型 {0}",
            "Texture {0}" => "纹理 {0}",
            "{0} joints | {1} clips{2}" => "{0} 个关节 | {1} 段动画{2}",
            " | Clip {0} @ {1} ms" => " | 动画 {0} @ {1} 毫秒",
            "Static mesh | {0} vertices | {1} triangles | {2} groups{3}" => {
                "静态网格 | {0} 个顶点 | {1} 个三角形 | {2} 个分组{3}"
            }
            " | Bounded preview" => " | 受限预览",
            "{0} {1} - {2} decoded bytes" => "{0} {1} - 已解码 {2} 字节",
            "{0} names · {1} skipped" => "{0} 个名称 · 已跳过 {1} 个",
            "{0} [{1}]  ·  Inspect" => "{0} [{1}]  ·  查看",
            "{0} local keys" => "{0} 个本地密钥",
            "{0}: {1}/{2} entries | {3} missing links | {4}/{5}" => {
                "{0}：{1}/{2} 条 | {3} 个缺失关联 | {4}/{5} 页"
            }
            "{0} [{1}] display {2} | {3} models / {4} textures" => {
                "{0} [{1}] 外观 {2} | {3} 个模型 / {4} 张纹理"
            }
            "{0} member items: {1}" => "{0} 个成员物品：{1}",
            "Options {0}/{1}" => "选项 {0}/{1}",
            "{0}: {1} ({2}/{3} supported choices)" => "{0}：{1}（{2}/{3} 受支持选项）",
            "Groups: {0}/{1} visible | {2}/{3}" => "分组：{0}/{1} 可见 | {2}/{3} 页",
            "{0} {1} ({2} triangles)" => "{0} {1}（{2} 个三角形）",
            "Install: {0}/{1} files | {2}/{3} | {4} selected" => {
                "安装清单：{0}/{1} 个文件 | {2}/{3} 页 | 已选 {4} 个"
            }
            "Tag: {0}" => "标签：{0}",
            "{0} ({1} bytes)" => "{0}（{1} 字节）",
            "WDT: {0} tiles | {1} selected | Page {2}/{3}" => {
                "WDT：{0} 个地块 | 已选 {1} 个 | 第 {2}/{3} 页"
            }
            "ADT: {0} chunks | Height {1} to {2}" => "ADT：{0} 个区块 | 高度 {1} 至 {2}",
            " (no ID)" => "（无 ID）",
            "Exported {0}" => "已导出 {0}",
            "Exported {0} | Failed {1} | Cancelled {2}{3}" => {
                "已导出 {0} | 失败 {1} | 已取消 {2}{3}"
            }
            "Exported {0} | Missing textures: {1} | Missing/unsupported animation tracks: {2}" => {
                "已导出 {0} | 缺失纹理：{1} | 缺失或不支持的动画轨道：{2}"
            }
            "Exported {0} tiles | Missing textures/placements: {1}" => {
                "已导出 {0} 个地块 | 缺失纹理或放置对象：{1}"
            }
            "Retail" => "正式服",
            "PTR" => "公开测试服",
            "PTR 2" => "公开测试服 2",
            "Beta" => "测试版",
            "Classic" => "怀旧服",
            "Classic Beta" => "怀旧服测试版",
            "Classic PTR" => "怀旧服公开测试服",
            "Classic Era" => "经典旧世",
            "Era PTR" => "经典旧世测试服",
            "Titan" => "泰坦",
            "Anniversary" => "周年纪念服",
            "Forever" => "永久服",
            "MPQ resource catalog loaded" => "MPQ 资源目录已加载",
            "WAV audio" => "WAV 音频",
            "AVI video" => "AVI 视频",
            "Ogg media" => "Ogg 媒体",
            "MP3 audio" => "MP3 音频",
            "MP4 media" => "MP4 媒体",
            "WebM/Matroska video" => "WebM/Matroska 视频",
            "OpenType font" => "OpenType 字体",
            "TrueType font" => "TrueType 字体",
            "Preview file limit reached. Restart the application to release temporary previews, or export RAW." => {
                "预览文件已达上限。请重启应用释放临时预览文件，或导出 RAW。"
            }
            "Unrecognized media or font signature" => "无法识别媒体或字体签名",
            "Item texture material tables unavailable" => "物品纹理材质表不可用",
            "Legacy MPQ (version unverified)" => "旧版 MPQ（版本未验证）",
            "Load a creature catalog with local DBD definitions first" => {
                "请先使用本地 DBD 定义加载生物目录"
            }
            "No supported NPC equipment geometry found" => "未找到受支持的 NPC 装备几何组件",
            "Reset NPC equipment" => "重置 NPC 装备",
            "Reset NPC equipment geometry" => "重置 NPC 装备几何组件",
            "Head" => "头部",
            "Shoulders" => "肩部",
            "Cape" => "背部",
            "Chest" => "胸部",
            "Shirt" => "衬衣",
            "Tabard" => "战袍",
            "Wrist" => "手腕",
            "Hands" => "手部",
            "Waist" => "腰部",
            "Legs" => "腿部",
            "Feet" => "脚部",
            "Main-hand" => "主手",
            "Off-hand" => "副手",
            "Apply NPC equipment" => "应用 NPC 装备",
            "Apply NPC equipment geometry" => "应用 NPC 装备几何组件",
            "Geosets, supported rigid attachments, collection models, helmet visibility and equipment skin layers." => {
                "支持几何组、刚性附件、集合模型、头盔可见性与装备皮肤叠层。"
            }
            "Geometry only; equipment resets manual group visibility. Attachments, textures and helmet rules are not applied." => {
                "仅调整几何组件；装备会重置手动分组可见性。不应用附着模型、纹理和头盔规则。"
            }
            "Data options" => "数据选项",
            "Hide data options" => "隐藏数据选项",
            "Resources" => "资源列表",
            "Preview and export" => "预览与导出",
            "Select a resource to preview and export." => "选择资源进行预览和导出。",
            "Resource workspace" => "资源工作区",
            "Listfile: {0} names" => "Listfile：{0} 个名称",
            "Load Listfile automatically" => "自动加载 Listfile",
            "Automatic listfile unavailable; import manually" => {
                "无法自动加载 Listfile；请手动导入"
            }
            "Open Local Installation (Recommended)" => "打开本地安装（推荐）",
            "Explore a locally installed World of Warcraft installation on your machine" => {
                "浏览当前电脑上已安装的魔兽世界资源"
            }
            "Use Battle.net CDN" => "使用 Battle.net CDN",
            "Explore available builds without installation directly from the Battle.net servers" => {
                "直接从 Battle.net 服务器浏览可用版本，无需安装游戏"
            }
            "Open Legacy Installation" => "打开旧版安装",
            "Explore a legacy MPQ-based installation on your machine" => {
                "浏览当前电脑上基于 MPQ 的旧版客户端"
            }
            "Select Build" => "选择版本",
            "Return to Installations" => "返回安装来源",
            "Website" => "网站",
            "World of Warcraft and related trademarks are registered trademarks of Blizzard Entertainment whom this application is not affiliated with." => {
                "World of Warcraft 及相关商标为暴雪娱乐的注册商标，本应用与该公司无关联。"
            }
            "Zones" => "区域",
            "Filter zones by ID or name" => "按区域 ID 或名称筛选",
            "{0} zones | Page {1}/{2}" => "{0} 个区域 | 第 {1}/{2} 页",
            "Phase" => "相位",
            "Phase {0}" => "相位 {0}",
            "Show Base Map" => "显示基础地图",
            "Show Overlays" => "显示叠加层",
            "Zone overlay metadata unavailable" => "区域叠加层元数据不可用",
            "Export Map" => "导出地图",
            "No map art available for this zone" => "该区域没有地图图块数据",
            "Select a zone to preview its map." => "选择区域预览地图。",
            "{0} x {1} | {2} tiles, {3} unavailable" => "{0} x {1} | {2} 个图块，{3} 个不可用",
            "Maps" => "地图",
            "Data" => "数据",
            "Text" => "文本",
            "Fonts" => "字体",
            "Videos" => "视频",
            "Models" => "模型",
            "Audio" => "音频",
            "Textures" => "纹理",
            "Browse Raw Client Files" => "浏览原始客户端文件",
            "Browse Install Manifest" => "浏览安装清单",
            "Zones (not migrated)" => "区域地图（尚未迁移）",
            "More" => "更多",
            "Load Listfile before selecting a resource category" => {
                "请先加载 Listfile，再选择资源分类"
            }
            "Choose local DBD folder" => "选择本地 DBD 目录",
            "Page {0} · {1} rows" => "第 {0} 页 · {1} 行",
            "Copy selected rows" => "复制选中行",
            "Search filters" => "搜索筛选",
            "Filter rows with Column:value and optional regular expressions; invalid regex falls back to literal matching." => {
                "使用 列名:值 筛选记录，可开启正则表达式；无效正则回退至普通文本匹配。"
            }
            "Filter data rows (Column:value)" => "筛选记录（列名:值）",
            "☑ Regex" => "☑ 正则",
            "☐ Regex" => "☐ 正则",
            "Filter data rows" => "筛选数据行",
            "Export selected CSV" => "导出选中行 CSV",
            "Copy selected SQL" => "复制选中行 SQL",
            "Export selected SQL" => "导出选中行 SQL",
            "Export all SQL" => "导出完整 SQL",
            "No TACT keys loaded" => "尚未加载 TACT 密钥",
            "{0} TACT keys" => "{0} 个 TACT 密钥",
            "Use automatic TACT keys" => "使用自动 TACT 密钥",
            "TACT keys are loaded automatically with CASC." => "TACT 密钥随 CASC 自动加载。",
            "Mip {0} / {1}" => "Mip {0} / {1}",
            "BLP (RAW)" => "BLP（原始）",
            "Palette" => "调色板",
            _ => english,
        }
    }

    /// Format numbered placeholders without reinterpreting inserted paths, IDs or diagnostics.
    /// Missing or unknown placeholders remain visible rather than dropping data.
    pub fn format(self, message: &str, args: &[&dyn std::fmt::Display]) -> String {
        use std::fmt::Write;
        let mut rest = self.text(message);
        let mut result = String::new();
        while let Some((prefix, placeholder)) = rest.split_once('{') {
            result.push_str(prefix);
            let Some((index, tail)) = placeholder.split_once('}') else {
                result.push('{');
                result.push_str(placeholder);
                return result;
            };
            if let Some(value) = index.parse::<usize>().ok().and_then(|i| args.get(i)) {
                let _ = write!(&mut result, "{value}");
            } else {
                result.push('{');
                result.push_str(index);
                result.push('}');
            }
            rest = tail;
        }
        result.push_str(rest);
        result
    }
}

/// Store user-facing notices as a template and unmodified arguments so the UI
/// can render them again on a language switch.
pub struct Notice {
    message: &'static str,
    args: Vec<String>,
}
impl Notice {
    pub fn new(message: &'static str, args: &[&dyn std::fmt::Display]) -> Self {
        Self {
            message,
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }
    pub fn render(&self, language: Language) -> String {
        let args: Vec<&dyn std::fmt::Display> = self
            .args
            .iter()
            .map(|arg| arg as &dyn std::fmt::Display)
            .collect();
        language.format(self.message, &args)
    }
}
impl From<&'static str> for Notice {
    fn from(message: &'static str) -> Self {
        Self::new(message, &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_notices_again_after_switch_without_replacing_inserted_values() {
        let path = "C:/asset/{1}.glb";
        let notice = Notice::new(
            "Exported {0} | Missing textures: {1} | Missing/unsupported animation tracks: {2}",
            &[&path, &2, &3],
        );
        assert_eq!(
            notice.render(Language::English),
            "Exported C:/asset/{1}.glb | Missing textures: 2 | Missing/unsupported animation tracks: 3"
        );
        assert_eq!(
            notice.render(Language::Chinese),
            "已导出 C:/asset/{1}.glb | 缺失纹理：2 | 缺失或不支持的动画轨道：3"
        );
        assert_eq!(
            Language::English.format("{1} {0} {9}", &[&"a", &"b"]),
            "b a {9}"
        );
    }

    #[test]
    fn language_codes_translate_and_fall_back_without_changing_identifiers() {
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), language);
        }
        assert_eq!(Language::from_code("unknown"), Language::English);
        assert_eq!(Language::Chinese.text("Choose a source"), "选择资源来源");
        assert_eq!(Language::English.text("Choose a source"), "Choose a source");
        assert_eq!(Language::Chinese.text("file_42.glb"), "file_42.glb");
    }
}
