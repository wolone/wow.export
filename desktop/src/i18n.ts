type MessageKey = "title" | "intro" | "select" | "busy" | "valid" | "next" | "language" | "probeTitle" | "probeHint" | "fileId" | "gameLocale" | "probe" | "probing" | "model" | "texture" | "noTexture" | "textureUnavailable" | "bytes"
  | "showPreview" | "previewLoading" | "previewLabel" | "previewHelp" | "previewReset" | "previewWebgl" | "texturedSections" | "fallbackSections"
  | "exportGlb" | "exporting" | "exportSaved"
export type ErrorCode = "missing_manifest" | "missing_data" | "unreadable" | "invalid_manifest" | "unsupported_product" | "unexpected"
  | "casc_missing" | "casc_corrupt" | "casc_unsupported" | "casc_encrypted" | "casc_limit"
  | "casc_not_model" | "casc_not_texture" | "casc_unsafe_path" | "casc_invalid_id"
  | "preview_no_skin" | "preview_skin_missing" | "preview_empty_mesh" | "preview_bad_response"
  | "export_failed" | "export_invalid" | "export_too_large" | "export_path"
  | "export_game_directory" | "export_exists" | "export_write"
type Dictionary = Record<MessageKey, string> & { errors: Record<ErrorCode, string> }

export const strings = {
  en: {
    language: "Interface language",
    title: "Local game installation",
    intro: "Select the World of Warcraft installation root containing .build.info and Data/data.",
    select: "Choose installation folder", busy: "Checking installation…",
    valid: "Retail build information found",
    next: "Local only. Preview and GLB export include basic static materials, but no animation.",
    exportGlb: "Export GLB", exporting: "Preparing GLB…", exportSaved: "Saved GLB",
    showPreview: "Preview model", previewLoading: "Loading model preview…",
    previewLabel: "Static 3D model preview", previewHelp: "Drag to orbit, scroll to zoom.",
    texturedSections: "Textured sections", fallbackSections: "Sections using the fallback material",
    previewReset: "Reset view", previewWebgl: "WebGL 2 is unavailable. Model and texture details are still available.",
    probeTitle: "Inspect a local model",
    probeHint: "Enter a known Retail M2 FileDataID. This reads the model and the first texture reference without downloading files.",
    fileId: "M2 FileDataID", gameLocale: "Game data locale",
    probe: "Read model", probing: "Reading local archives…",
    model: "Model", texture: "First texture", noTexture: "No nonzero texture FileDataID in this model.",
    textureUnavailable: "Could not read texture", bytes: "bytes",
    errors: {
      missing_manifest: "No .build.info file was found. Choose the game root, not the _retail_ subfolder.",
      missing_data: "The Data/data folder is missing.",
      unreadable: "The installation metadata could not be read.",
      invalid_manifest: "The installation manifest is invalid or too large.",
      unsupported_product: "No Retail (wow) build was found in this installation.",
      unexpected: "The operation could not be completed.",
      casc_missing: "A required file is not present locally, or the FileDataID does not exist for this game locale.",
      casc_corrupt: "A CASC file is malformed or failed its integrity check.",
      casc_unsupported: "This CASC format or installation layout is not supported yet.",
      casc_encrypted: "The local resource contains encrypted blocks, which are not supported yet.",
      casc_limit: "The local resource exceeds the preview's processing limit.",
      casc_not_model: "This FileDataID does not refer to a supported MD21 model.",
      casc_not_texture: "The referenced file is not a BLP2 texture.",
      casc_unsafe_path: "A required file resolves outside the selected installation.",
      casc_invalid_id: "Enter a FileDataID between 1 and 4294967295.",
      preview_no_skin: "This model does not declare a primary SKIN file.",
      preview_skin_missing: "The primary SKIN file is missing from the local installation.",
      preview_empty_mesh: "The model does not contain any previewable geometry.",
      preview_bad_response: "The desktop app returned invalid geometry.",
      export_failed: "The model could not be converted to GLB.",
      export_invalid: "The GLB data is invalid.",
      export_too_large: "The GLB exceeds the 64 MiB export limit.",
      export_path: "Choose a local file with the .glb extension.",
      export_game_directory: "Choose a folder outside the game installation.",
      export_exists: "A file already exists at this location. Choose a new name; the existing file was not changed.",
      export_write: "Could not write the GLB. Check the folder permissions and available space.",
    },
  },
  "zh-CN": {
    language: "界面语言",
    title: "本地游戏安装",
    intro: "请选择包含 .build.info 和 Data/data 的《魔兽世界》安装根目录。",
    select: "选择安装目录", busy: "正在检查安装…",
    valid: "已找到正式服构建信息",
    next: "仅读取本地文件。预览和 GLB 导出支持基础静态材质，不含动画。",
    exportGlb: "导出 GLB", exporting: "正在准备 GLB…", exportSaved: "GLB 已保存",
    showPreview: "预览模型", previewLoading: "正在加载模型预览…",
    previewLabel: "静态 3D 模型预览", previewHelp: "拖动旋转，滚轮缩放。",
    texturedSections: "已贴图的网格", fallbackSections: "使用默认材质的网格",
    previewReset: "重置视角", previewWebgl: "WebGL 2 不可用，仍可查看模型及贴图信息。",
    probeTitle: "检查本地模型",
    probeHint: "输入已知的正式服 M2 FileDataID。应用仅读取本地模型及其引用的第一张贴图，不下载文件。",
    fileId: "M2 FileDataID", gameLocale: "游戏资源语言",
    probe: "读取模型", probing: "正在读取本地归档…",
    model: "模型", texture: "第一张贴图", noTexture: "此模型没有非零的贴图 FileDataID。",
    textureUnavailable: "未能读取贴图", bytes: "字节",
    errors: {
      missing_manifest: "没有找到 .build.info。请选择游戏安装根目录，而不是 _retail_ 子目录。",
      missing_data: "没有找到 Data/data 目录。",
      unreadable: "无法读取安装信息。",
      invalid_manifest: "安装信息格式无效或文件过大。",
      unsupported_product: "此安装中没有找到正式服（wow）构建。",
      unexpected: "无法完成此操作。",
      casc_missing: "本地缺少所需文件，或当前游戏资源语言下没有此 FileDataID。",
      casc_corrupt: "CASC 文件格式异常或未通过完整性校验。",
      casc_unsupported: "暂不支持此 CASC 格式或安装布局。",
      casc_encrypted: "本地资源含有暂不支持的加密数据块。",
      casc_limit: "本地资源超过预览版的处理上限。",
      casc_not_model: "此 FileDataID 并非受支持的 MD21 模型。",
      casc_not_texture: "引用的文件不是 BLP2 贴图。",
      casc_unsafe_path: "所需文件指向所选安装目录之外。",
      casc_invalid_id: "请输入 1 到 4294967295 之间的 FileDataID。",
      preview_no_skin: "模型未声明主 SKIN 文件。",
      preview_skin_missing: "本地安装中缺少主 SKIN 文件。",
      preview_empty_mesh: "模型没有可预览的几何。",
      preview_bad_response: "桌面应用返回的几何数据无效。",
      export_failed: "无法将此模型转换为 GLB。",
      export_invalid: "GLB 数据无效。",
      export_too_large: "GLB 超出 64 MiB 的导出上限。",
      export_path: "请选择扩展名为 .glb 的本地文件。",
      export_game_directory: "请选择游戏安装目录之外的文件夹。",
      export_exists: "同名文件已存在，未覆盖。请另选文件名。",
      export_write: "无法写入 GLB，请检查目录权限和剩余空间。",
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
