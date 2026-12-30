# 架构决策与风险（ADR）

记录状态：**Accepted** 为项目明确约束或本阶段设计约束；**Proposed** 为需要原型/数据验证的方案；**Rejected** 只在实测与讨论后记录，不代表尚未探索的方案失败。

| ID | 状态 | 决策 |
| --- | --- | --- |
| ADR-001 | Accepted | Rust + GPUI 重构；Windows x64 首发目标；rust 分支开发，main 保留 |
| ADR-002 | Accepted | 模块隔离、先无界面测试，逐步建立 Cargo workspace；保持旧 JS 对照，功能等价后才清理 |
| ADR-003 | Accepted | 导出格式及配置向后兼容；破坏性或新格式用版本化契约 |
| ADR-004 | Accepted | GPUI / gpui_platform 0.3.0，Cargo.lock 固定依赖；Windows 调试构建与启动已验证，无额外 patch |
| ADR-005 | Accepted（显示接口） | 独立 BGRA 帧经 GPUI RenderImage 显示，透视投影、旋转、resize 和旧图释放请求已验证。真正模型 GPU 后端在 M4 对照实际硬件选择，不提前引入重型依赖。 |
| ADR-006 | Proposed | 异步执行器、缓存持久化与空间配额策略；M2 实测后选定 |
| ADR-007 | Accepted | 先用合成 fixture + 合规本地对照，禁止提交受保护游戏文件或密钥 |
| ADR-008 | Proposed | UE 坐标转换与高度 metadata sidecar，先保持原格式、通过地图样本验证 |

## ADR-001/002：迁移策略

理由：当前 NW.js/Vue 耦合度较高；Rust 有利于独立资源解析、内存管理和本地分发，GPUI 提供原生 Rust 界面。代码和数据语义分离可以让测试不依赖桌面和 GPU。后果：需要维护短期双实现，有新旧输出差异的成本，但可逐项回滚和排查；不预先承诺性能提升。

## ADR-004/005：GPU 风险

GPUI 官方文档说明 Windows UI 路径使用 Direct3D 11/DirectWrite；这不意味着可以直接把其他 3D 后端纹理作为 GPUI 元素。不要根据旧版 Zed/GPU 示例盲锁 API。M1 以最小应用、可交互渲染、设备与内存回收为依据，记录测试设备、版本、帧耗时及选择。参考：https://github.com/zed-industries/gpui 和 https://github.com/zed-industries/gpui/blob/main/docs/src/platforms/windows.md 。

## ADR-003/008：兼容性

保留 map/asset 引用关系和元数据，是自动导入 Blender/UE 的基础；优先维持旧 exporter 的语义。UE 特定单位/轴变换、材质复杂性、Landscape 分辨率不由本体默认假设，先写明测试样本与目标版本，再扩展 sidecar 或独立 adapter。新扩展不得破坏既有 Blender 插件。

## 许可证与依赖

原仓库 LICENSE、LEGAL 中含 MIT 和相关第三方许可，保留原版权声明。独立 GPUI 官方仓库声明 Apache-2.0；采用具体 revision 时再检查实际 LICENSE 与所有依赖，不能把整个 Zed 工程许可证和 GPUI 混用。新增库须有必要性说明；优先 Rust 标准库与维护良好的依赖。实际许可证、补丁和版本结果于 M1 更新。

## ADR-009：MPQ 解码复用成熟格式库

- wow-mpq 0.7.0（MIT / Apache-2.0，MSRV 1.92，default-features=false），官方 API：https://docs.rs/wow-mpq/0.7.0/wow_mpq/
- MPQ 多种压缩、加密、版本及分段处理复杂；复用纯 Rust 库而非自行维护数千行解码。新增锁定传递依赖以换取格式覆盖；调用端限制目录/归档数量、表项数、文件及 listfile 大小，检查长度。只读，测试用合成归档；不自动下载任何实际游戏素材。命名全量文件按归档优先级覆盖；差分 patch、真实客户端归档仍待验证。
