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
            "Language" => "界面语言",
            "Source" => "资源来源",
            "Choose a source" => "选择资源来源",
            "Models · Maps · Textures" => "模型 · 地图 · 纹理",
            "Unavailable until migrated" => "功能正在迁移",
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
            "Clear selection" => "清除选择",
            "Batch RAW" => "批量 RAW",
            "Batch PNG" => "批量 PNG",
            "Batch WebP" => "批量 WebP",
            "Overwrite ON" => "允许覆盖",
            "No overwrite" => "不覆盖",
            "Export RAW" => "导出 RAW",
            "Open with Windows viewer" => "使用 Windows 查看器打开",
            "Import DBD" => "导入 DBD",
            "Copy text" => "复制文本",
            "Mip -" => "上一 Mip",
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
            "Load character geoset options" => "加载角色几何组件选项",
            "Geometry only; choices reset manual group visibility. Materials, dependent choices and equipment are not applied." => {
                "仅调整几何组件；选择后将重置手动分组可见性。不应用材质、依赖选项和装备。"
            }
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
            _ => english,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
