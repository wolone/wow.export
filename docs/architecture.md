# 目标架构

## 1. 设计原则

- 核心逻辑可无界面测试；GPUI 只处理交互和可观察的视图状态。
- 按业务边界拆分模块而非逐个翻译 JS 文件；优先标准库和明确类型。
- 资源通过 FileDataID/规范化路径访问，文件来源、解析与输出各自独立。
- 大文件、图形、压缩、地图瓦片采用有界内存和增量处理；界面线程只接收进度/结果。
- 保留原实现，先证明端到端路径，再扩大功能覆盖。

## 2. Cargo workspace（M1 已创建 app/core；其余为后续目标）

~~~text
wow.export/
  Cargo.toml
  Cargo.lock
  rust-toolchain.toml
  crates/
    app/          # 可执行程序、GPUI 界面、应用会话
    core/         # 资源标识、错误、配置、任务与领域数据契约
    storage/      # CASC/CDN/MPQ、listfile、缓存
    formats/      # BLP、DB2/DBC、M2/WMO/ADT/WDT/动画等解析
    export/       # 格式转换、writer、文件树与依赖处理
    render/       # 预览场景、相机、GPU 资源、渲染后端
  tests/fixtures/ # 合法合成样本与预期输出
  docs/
  src/            # 迁移期间保留原 JS 代码
  addons/blender/ # 现有插件及兼容性参照
~~~

初期可以让 export/render 内部模块先共用一个 crate，只有边界经验证后再独立。禁止为了目录规划制造空 crate。

| 模块 | 依赖 |
| --- | --- |
| core | 标准库及最少公共类型依赖 |
| storage | core |
| formats | core |
| export | core、formats；通过资源读取接口获取依赖 |
| render | core、formats；GPU 设备与表面适配 |
| app | 所有上层模块；唯一拥有 GPUI 视图和应用生命周期 |

formats 不直接依赖网络、文件系统或 GPUI；storage 不理解三维模型语义；export 不依赖 render 的 UI 或 GPU 场景（特殊地形烘焙允许经过明确的渲染服务接口）。

## 3. 数据流

~~~text
GPUI view -> app command -> job queue -> ResourceSource
                               |          |-> Local CASC / Remote CASC / MPQ
                               |          |-> listfile / cache
                               v
                            typed parser
                            /          \
                     SceneAsset       ExportPlan -> Writer -> output
                         |                         |
                       render                    manifest
                         \-------------------------/
                              typed progress/error -> GPUI
~~~

核心对象拟议：ResourceId（FileDataID 或归档路径）、BuildInfo（product/build/locale）、ResourceSource（读取字节/流、存在性查询）、Asset（解析后结构）、ExportRequest/ExportResult（配置、产出、警告）、JobState（queued/running/succeeded/failed/cancelled）。先确定最小契约，暂不承诺 API 签名。

## 4. 不可信数据与资源生命周期

按格式版本分派解析；所有 count、offset、长度、压缩输出进行边界及上限校验，使用 checked 运算，避免 zip bomb、路径穿越和恶意文件。输出必须位于明确选择的目录，写入临时文件后原子替换；失败不能破坏旧文件。错误包含资源 ID、阶段、原因；敏感密钥与路径不得写入共享日志。缓存按 product/build/locale 隔离，定额、清理、重试有明确策略。

使用 GPUI 的前台更新机制回传状态，后台执行 I/O、解码、导出；CPU 重任务与网络分别限流。先选定一个异步执行器，避免无意嵌套多个 runtime。取消在瓦片、文件、解压和导出边界检查；构建切换增加 session generation，旧任务完成后不得覆盖新界面状态。大资产按需加载，LRU 限额，避免每次刷新克隆整份数据。

## 5. GPUI 与 3D

GPUI 的职责是窗口、菜单、列表、布局、输入、命令和结果呈现，不假定其 UI GPU 绘制 API 自动具备通用 3D 场景能力。模型/地图使用独立 SceneAsset、相机、材质、网格和动画模型；渲染后端选型须经过 M1 原型：

1. 在 Windows x64 运行官方基础 GPUI 窗口，验证焦点、中文输入、DPI、发布构建。
2. 验证一个三角形/离屏 RGBA 图像在 GPUI 视图内显示、resize、相机交互和资源回收。
3. 比较 GPUI 支持的纹理互操作、独立 wgpu 离屏渲染+图像提交等可用路线。未实测零拷贝、跨 GPU 后端共享、帧率前不承诺。
4. 若只能 CPU 回读，记录拷贝成本与帧率，优先静态预览，不阻塞读取/导出；保持渲染接口可替换。

GPUI 官方：[仓库](https://github.com/zed-industries/gpui)、[示例](https://gpui.rs/examples/patterns/)、[Windows 构建](https://github.com/zed-industries/gpui/blob/main/docs/src/platforms/windows.md)。具体版本、API 与传递依赖补丁在原型成功后锁定。

## 6. 界面

保留源选择/设置、左侧功能导航、可搜索虚拟列表、中心预览、右侧参数、底部或弹层进度。先完成资源列表、过滤、导出与取消；后续逐步迁移模型、地图、角色和数据库预览。GPUI 的 Entity/Render 与明确状态替代 Vue 响应式全局对象；不要复制旧 core.view 巨型共享状态。列表按需分页/虚拟化，细粒度通知，支持键盘、拖放、剪贴板和系统文件选择器的验收测试。
