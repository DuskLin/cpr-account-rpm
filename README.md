# CPR 账号 RPM 限流

CPR 完成选号后，插件为每个上游账号独立执行相同的 RPM 上限。所有命中的 Client Key 和模型共享该账号最近 60 秒的额度。客户端不需要改配置

## 安装与启用

适用于 Linux x86_64 GNU 网关。请按运行 CPR 的服务器或容器选择安装包

1. 在 CPR 管理端打开「插件 → 插件管理 → 安装插件 → GitHub」，填写 `DuskLin/cpr-account-rpm`。标签留空获取最新稳定版，下载认证选「无需认证」。也可以从 [GitHub Releases](https://github.com/DuskLin/cpr-account-rpm/releases/latest) 下载 `local.account-rpm-0.2.1-x86_64-unknown-linux-gnu.tar.gz`，通过「上传包」安装
2. 核对平台、版本和 SHA-256，信任来源后确认安装。插件以网关的系统身份运行，宿主不提供进程沙箱
3. 在「账号 RPM 限流 → 设置 → 插件参数」填写每个账号的 RPM 上限，点「保存并启用」。首次安装缺少必填上限时保持停用
4. 从左侧「插件 → 账号 RPM 监控」查看使用情况。需要暂停限流时可在插件管理中停用插件

已安装本地 v0.2.0 的用户可在插件详情中切换版本。插件 ID 仍为 `local.account-rpm`，切换后请核对 RPM、排队参数和绑定范围

宿主版本范围为 `>=3.65.0, <=3.66.0-rc.3`，使用清单 v2、RPC v7、middleware v6 的 attempt 阶段及 management v2。默认绑定覆盖全部适用请求，故障策略为拒绝。若在高级设置里缩小范围，未命中的请求不受限制，也不参与统计

![插件参数设置示例](docs/settings.png)

| 插件参数 | 配置键 | 默认值 | 说明 |
| --- | --- | --- | --- |
| 每个账号的 RPM 上限 | `rpm` | 必填 | 1 至 4294967295 的整数，所有账号统一使用 |
| 每个账号最多排队数 | `maxWaiting` | 10 | 0 至 128，0 表示不排队 |
| 最长等待时间（秒） | `queueTimeoutSeconds` | 15 | 1 至 120，从本次尝试进入插件队列起计算 |

## 计数与排队

- 只有 CPR 选定账号后进入插件的尝试才会计数。插件不注册调度器，不指定、排除或切换账号。会话亲和、续接、模型权限、权重、故障重试和 Key 限额由 CPR 控制
- 放行时记录一个时间点，满 60 秒逐个释放。单次流式响应无论有多少帧只计一次。放行后发生失败或断连，已用次数仍保留至窗口过期。CPR 发起的新尝试按本次选定的账号重新准入
- 同一账号满额后先到先等，其他账号独立处理。排队中取消或超时不计入 RPM。即使其他账号空闲，插件也只等待 CPR 本次选定的账号
- 例如上限设为 20，最近 60 秒已经放行 20 次。最早一次发生在 56 秒前，队首通常再等约 4 秒即可放行。如果最早一次只过去 10 秒，默认等待 15 秒后会超时
- **等待占用 CPR 已分配的账号并发名额**，还会占用已有的 Key 并发名额。CPR 的并发队列独立运作，监控页只显示插件内排队数。请求总时限和客户端取消仍然有效
- 插件最多同时容纳 128 个等待请求，给其余调用和监控留出空间。账号队列或总队列已满时直接拒绝。队满与超时在所测 Responses HTTP 入口返回 `403 policy_denied`，可在监控中分别核对原因。CPR 的 Key 限额可在进入插件前拒绝请求
- 每个插件进程单独计数。重启、重新启用或修改配置创建新进程后，窗口和累计统计从零开始。多个网关实例不共享计数。若宿主另有账号 RPM 限制，请避免对同一批请求重复启用

## 实时监控

页面默认每 2 秒读取插件内存中的用量，每分钟更新账号目录。切到后台暂停，返回时刷新。手动刷新同时更新目录和计数。页面只展示账号 ID、名称、平台、启停状态和插件统计，不主动访问上游，不记录密钥或请求正文

- 当前总 RPM 为各账号最近 60 秒放行次数之和。下次释放表示最早一条记录离开窗口的剩余时间，队列中靠后的请求可能需要等待更久
- 「本次启动以来」统计放行、排队、排队后放行、超时、队满拒绝和取消。平均等待只统计成功等到名额的请求
- 可搜索名称、账号 ID 或平台，按状态筛选，按使用率、排队数或账号名称排序。筛选只影响明细

![隔离 CPR 实例中的监控页，使用模拟上游和测试账号](docs/monitor.png)

[深色模式](docs/monitor-dark.png) · [窄屏](docs/monitor-mobile.png)

## 源码构建

使用 Rust 1.99.1、Node.js 24 及项目指定的 pnpm 12.6.0。SDK 依赖固定于 CPR 提交 `15a7b256e1865a7b372b3200c061b33f0bab0bf6`。先准备对应平台工具链和来自 CPR 的 `cpr-plugin` CLI。在 Linux x86_64 GNU 上从本项目根目录执行

```bash
cargo install --locked --git https://github.com/zyycn/codex-proxy-rs.git --rev 15a7b256e1865a7b372b3200c061b33f0bab0bf6 codex-proxy-plugin-cli
(cd frontend && pnpm install --frozen-lockfile && pnpm lint)
cargo fmt --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
bash scripts/package x86_64-unknown-linux-gnu
(cd dist && sha256sum -c *.sha256)
```

CLI 不在 PATH 时，通过 `PLUGIN_CLI` 指定可执行文件的绝对路径。打包脚本运行前端类型检查、生产构建和 Rust 发布构建，输出安装包与摘要到 `dist/`。跨平台构建另需目标平台链接器
