type MessageKey = "title" | "intro" | "select" | "busy" | "valid" | "next" | "language"
export type ErrorCode = "missing_manifest" | "missing_data" | "unreadable" | "invalid_manifest" | "unsupported_product" | "unexpected"
type Dictionary = Record<MessageKey, string> & { errors: Record<ErrorCode, string> }

export const strings = {
  en: {
    language: "Interface language",
    title: "Local game installation",
    intro: "Select the World of Warcraft installation root containing .build.info and Data/data.",
    select: "Choose installation folder", busy: "Checking installation…",
    valid: "Retail build information found",
    next: "This only checks the installation. Model reading and export are not available yet.",
    errors: {
      missing_manifest: "No .build.info file was found. Choose the game root, not the _retail_ subfolder.",
      missing_data: "The Data/data folder is missing.",
      unreadable: "The installation metadata could not be read.",
      invalid_manifest: "The installation manifest is invalid or too large.",
      unsupported_product: "No Retail (wow) build was found in this installation.",
      unexpected: "The folder could not be checked.",
    },
  },
  "zh-CN": {
    language: "界面语言",
    title: "本地游戏安装",
    intro: "请选择包含 .build.info 和 Data/data 的《魔兽世界》安装根目录。",
    select: "选择安装目录", busy: "正在检查安装…",
    valid: "已找到正式服构建信息",
    next: "目前仅检查安装目录，尚不支持读取模型或导出。",
    errors: {
      missing_manifest: "没有找到 .build.info。请选择游戏安装根目录，而不是 _retail_ 子目录。",
      missing_data: "没有找到 Data/data 目录。",
      unreadable: "无法读取安装信息。",
      invalid_manifest: "安装信息格式无效或文件过大。",
      unsupported_product: "此安装中没有找到正式服（wow）构建。",
      unexpected: "无法检查这个目录。",
    },
  },
} as const satisfies Record<string, Dictionary>

export type Locale = keyof typeof strings
export const languageLabels = {
  en: "English",
  "zh-CN": "简体中文",
} satisfies Record<Locale, string>

export function getLocale(value: string | null): Locale {
  return value && Object.hasOwn(strings, value) ? value as Locale : "en"
}
