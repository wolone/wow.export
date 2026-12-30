# 多语言开发

界面语言和 WoW 游戏资源 locale 独立；切换界面语言不会变更资源读取、DB2 版本、文件 ID、选中项或导出格式。左侧语言按钮即时更新界面，英文为缺省／未知语言回退，首批支持 en 和 zh-CN。语言码存入现有 LOCALAPPDATA/wow.export-rust/preferences.json 的 ui_language 字段，与旧版配置兼容；测试窗口不修改实际偏好。

## 维护约定

- 界面固定文案集中在 crates/app/src/i18n.rs。使用 SourceView::t 仅转换显示文字，保持原始资源名称、ID、查询、路径、数据字段、格式、导出命名与内部诊断原样。
- 不在按钮事件或业务分支依赖译文。增加语言时扩展 Language 和对应文案，缺失词条仍回退英文。
- 动态状态和详细错误分阶段迁移，保留原始诊断内容。第一阶段覆盖来源、导航、资源搜索、目录、模型预览、导出操作与主要路径选择器；并非所有文案均已翻译。
- 使用 cargo fmt --all -- --check、cargo clippy --workspace --all-targets --offline --locked -- -D warnings、cargo test --workspace --all-targets --offline --locked。实际 --smoke-source 流程同时验证实时切换以及游戏资源 locale 不变。
