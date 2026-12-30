# AI 网关

网关与站点共用 Rust 进程、MySQL、HTTPS 和管理账号。无需另开端口或部署 Python。仅配置网关不会改变站内助手的上游，也不会自动导入其他程序的配置、会话或密钥。

| 用途 | 生产示例 | Vite 本地地址 |
| --- | --- | --- |
| 管理 | `https://admin.example.com/ai-gateway` | `/admin/ai-gateway` |
| 网页对话 | `https://www.example.com/chat` | `/chat` |
| OpenAI 兼容 Base URL | `https://www.example.com/api/v1/ai` | `/api/v1/ai` |

## 首次接入

1. 打开「后台 → 基础设施 → AI 网关 → 上游服务」。选择预设或自定义服务，填写地址和密钥。点击「测连通」读取模型列表。部分上游只开放推理，这时可以直接在下一步试用模型。
2. 在「模型路由」添加别名和上游模型 ID。例子是将 `writer` 指向服务商账号可用的模型。第一条启用的路由可设为默认。系统提示词会放在客户端提示之前，默认温度和输出长度可以由调用方覆盖。别名区分大小写，`default` 保留给默认路由。
3. 在「对话测试」验证流式回答。试用和对话可能产生服务商费用。在「访问密钥」为每个客户端单独生成设备密钥，按需勾选授权模型并设置每分钟请求上限。复制时仅显示一次，丢失后撤销并新建。
4. 网页对话用密钥连接，支持切换模型、重新生成、停止、粘贴截图和拖入文件。刷新页面会清空本页对话、附件和密钥。切换历史对话时只保留文字。
5. 可选。在「设置」打开「站内 AI 助手使用默认路由」，让待办解析、笔记和文章助手直接走网关。请先确认模型可以接收这些内容。停用或移除默认路由后，助手将报错，避免把内容意外发给其他上游。关闭接管即可恢复运维中心和环境变量中的独立设置。

### 上游

| 协议 | 地址与支持范围 |
| --- | --- |
| OpenAI 兼容 | 填写 API 根地址，例如 `https://api.openai.com/v1`。预设包括 DeepSeek、硅基流动、OpenRouter、Ollama。可连接 vLLM 等兼容服务。 |
| [Gemini Interactions](https://ai.google.dev/gemini-api/docs/interactions) | 默认 `https://generativelanguage.googleapis.com/v1beta`，请求带 `store=false`，多轮由客户端传入。 |
| [Claude Messages](https://platform.claude.com/docs/en/build-with-claude/streaming) | 默认 `https://api.anthropic.com/v1`，自动合并相邻同角色消息，音频输入会被拒绝。 |

只配置受信任的上游。服务端从自身网络访问上游，支持内网服务。容器中的 `127.0.0.1` 指容器自身，外部 Ollama 应使用容器可达的地址。公网请用 HTTPS。网关不跟随重定向，更换地址或协议须重新输入或清除原密钥。连通性检查使用同一地址下的模型列表接口。

## 调用

将域名换成自己的站点，用环境变量 `AI_KEY` 提供密钥。SDK 中直接填写上表的 Base URL，无需再添加 `/v1`。

```bash
base=https://www.example.com/api/v1/ai
curl -fsS "$base/models" -H "Authorization: Bearer $AI_KEY"
curl -N "$base/ask/writer" -H "X-API-Key: $AI_KEY" --data-binary "解释一下缓存"
curl -N "$base/chat/completions" \
  -H "Authorization: Bearer $AI_KEY" -H 'Content-Type: application/json' \
  -d '{"model":"writer","messages":[{"role":"user","content":"你好"}],"stream":true,"stream_options":{"include_usage":true}}'
```

- `GET /health` 检查网关进程。模型列表和推理接口都需要密钥。只支持上述 OpenAI 兼容子集，不转发未知路径、工具调用或任意请求头。
- `POST /ask` 和 `POST /ask/{别名}` 使用 UTF-8 文本输入与流式文本输出。省略模型时需存在已启用且已授权的默认路由。
- `POST /chat/completions` 支持普通 JSON 和 SSE。支持 `temperature`、`top_p`、`stop`、`max_tokens` 或 `max_completion_tokens`。SSE 客户端应忽略以冒号开头的心跳，处理流中的 `error`，并检查 `[DONE]`。
- 请求上限 16 MiB，最多 256 条消息，每条最多 10 个附件，单件解码后最多 10 MiB。支持图片（PNG、JPEG、WebP、GIF）、PDF 和模型支持的音频。图片使用 `image_url.url` 中的 data URI，PDF 使用 `file.file_data` 中的 data URI，音频使用 `input_audio.data` 和 `format`。网关不下载远程附件。反向代理的请求大小限制也会生效。

## Rust 命令行客户端

需要 Rust 与 Cargo。后台「客户端」提供 Linux、macOS 和 Windows 安装命令，从本站获取源码和锁文件，使用 Cargo 编译安装。首次安装需要能访问依赖源。已登录的客户端可运行 `ai update`，核对网关地址并确认后重新编译安装。也可以在项目根目录安装或更新。

```bash
cargo install --locked --path backend/gateway/client --force
ai login https://www.example.com/api/v1/ai
ai ls
ai use writer
ai @writer 解释一下这个函数
ai -c 再简短些
ai -f screenshot.png 解释这张图
git diff | ai 总结变更
ai logout
```

直接运行 `ai` 进入多轮模式。输入 `/m 别名` 切换模型，`/f 路径` 添加文件，`/p` 读取截图，`/c` 清空，`/q` 退出。Linux 截图需要 wl-paste 或 xclip，macOS 需要 pngpaste。命令行支持 `-p`、`--think` 和 `-x`，生成的命令只展示，不会执行。与现有文件同名的命令行参数会作为附件发送，发送前请确认文件不含敏感信息。

配置和最近 20 轮对话文字存放在当前用户的 `~/.qingci-ai`，本机明文保存，Unix 新文件权限为 0600。可用 `AIGW_HOME` 修改目录。自动化可设置 `AIGW_URL`、`AIGW_API_KEY` 和 `AIGW_MODEL`。请避免在共享设备长期保存凭据。退出登录清除本地配置和历史，长期密钥在后台撤销。

## 安全与部署

- 管理接口统一位于 `/api/v1/ai/admin`，复用站点登录、二次验证和操作审计。网页对话无需管理员密码。管理员可以签发绑定当前来源 IP 和登录会话的临时密钥，最多有效 24 小时，注销、撤销或网关重启后失效。临时密钥可用全部启用模型，只授予推理权限。
- 长期设备密钥只存摘要和展示前缀，授权按路由 ID 判断。上游凭据使用站点 `FERNET_KEY` 加密，请保管灾备密钥包。数据库迁移会创建四张独立表。WebDAV 备份的安全设置涵盖上游、模型路由及长期密钥。选择保留本机安全设置时不覆盖这些数据。
- 每个 Rust 进程最多同时处理 4 个推理或探测请求。设备频率按最近 60 秒计算，0 表示取消该项限制。临时密钥每分钟最多 60 次。频率记录和临时密钥只在当前进程内有效，多副本部署需要会话亲和和额外的全局限流。
- 调用日志只记录请求元数据，包括时间、来源 IP、设备标识、模型别名、服务名称、状态、耗时和用量。按批次清理约 30 天前或超出约 5 万条的记录，可手动清空。上游未返回的用量记为 0，统计仅供参考。WebDAV 不导出调用日志，整库备份包含日志。
- 独立反代需要同步更新站点片段，关闭此路径响应缓冲，并将读超时设为 620 秒。无需修改 DNS 或开放新监听端口。
