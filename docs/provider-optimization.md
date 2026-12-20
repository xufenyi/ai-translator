# 请求优化开发指南

[返回开发者入口](development.md)

服务商配置里的「启用请求优化」用于选择给特定接口和模型附加的请求参数。普通服务商可以保持此开关关闭，按基础接口发请求。

## 请求怎样构建

1. [Settings](../src/settings.rs) 中的服务商记录分别保存 `protocol`、`optimization` 和 `optimize`。新增服务商默认采用通用方案，优化开关关闭。
2. [TranslationRequest::prepare](../src/translation.rs) 校验地址和模型。开启优化时，才把预设、协议和 API 模型名交给 [Parameter::choose](../src/translation/provider.rs)。模型名的大小写仅在匹配规则中归一化。发送请求时保留服务商提供的原始名称。
3. 基础请求体在 [TranslationClient::request](../src/translation.rs) 中构建。Responses 使用 `input`，Chat Completions 使用 `messages`。匹配到的优化参数由 `Parameter::add_to` 写入。
4. 服务商以 HTTP `400` 或 `422` 明确拒绝本次附加的参数时，客户端移除该参数再试一次。判断由 `Parameter::rejected` 完成，同时检查字段名和拒绝信号。

当前规则按应用代码执行，具体模型白名单以 [provider.rs](../src/translation/provider.rs) 为准。

| 方案 | 应用中的匹配和请求参数 |
| --- | --- |
| 通用 | 使用基础请求体 |
| OpenAI | 部分 GPT‑5、o3、o4-mini 模型。Responses 写入 `reasoning.effort`，Chat Completions 写入 `reasoning_effort` |
| 阿里云百炼 | Qwen 的 Responses 请求可写入 `reasoning.effort`。匹配的 Chat Completions 请求可写入 `enable_thinking`，其中排除 `qwen3.7-plus` 模型族 |
| 智谱 AI | 匹配的 GLM 模型在 Chat Completions 请求中使用 `reasoning_effort` 或 `thinking.type` |
| 小米 MiMo | 匹配的 MiMo 模型在 Responses 使用 `reasoning.effort`，在 Chat Completions 使用 `thinking.type` |

## 新增一个方案

1. 从服务商的接口说明或可复现的请求中确认协议、API 模型名范围、JSON 字段和值。先尝试用基础接口完成翻译。
2. 在 [src/settings.rs](../src/settings.rs) 的 `Optimization` 中增加枚举项。默认采用 Serde 的 `snake_case`，如 `ExampleCloud` 对应保存值 `example_cloud`。已有枚举的保存值属于配置格式，改名时要考虑已有配置。
3. 在 [src/preferences/forms.rs](../src/preferences/forms.rs) 的 `strategy_menu` 中加入选项，在 `strategy_name` 中填写显示名称。保存时仍使用每个服务商自己的「启用请求优化」状态。
4. 在 [src/translation/provider.rs](../src/translation/provider.rs) 的 `Parameter::choose` 增加匹配分支，限制到确实支持参数的接口和模型。已有 `Parameter` 能表达同样的字段和值时直接复用。
5. 需要新 JSON 结构时添加 `Parameter` 变体，在 `add_to` 写入字段，并在 `field_names` 列出服务商错误里实际引用的字段名，例如字段的完整路径。维持明确拒绝才回退一次的行为。

例如，假定某个新服务商仅允许 `example-translate-` 系列模型在 Chat Completions 中发送 `"enable_thinking": false`，就可以复用现有参数。以下分支放在 `Parameter::choose` 的默认分支之前。

~~~rust
(Optimization::ExampleCloud, Protocol::ChatCompletions)
    if model.starts_with("example-translate-") =>
{
    Some(Self::EnableThinking)
}
~~~

如果只验证过少数固定模型，使用明确白名单。接口和模型的适配规则应集中在这一模块。新增第三种传输协议时，还需要单独处理端点、请求体和响应解码。

## 用模拟服务验收

在 [tests/translation_core.rs](../tests/translation_core.rs) 复用回环模拟服务及现有的参数拒绝测试。测试服务记录实际收到的 JSON 和请求次数，适合同时检查正常请求与回退。

- 开关打开且命中协议和模型时，请求体含预期字段和值。
- 开关关闭、协议不匹配、模型不匹配时，请求使用基础请求体。
- 模拟 `400` 或 `422` 明确拒绝该字段，断言第二条请求仍用原模型和提示词，且优化字段已去掉。如果第二条也失败，仍只有两条请求。
- 模拟其他字段的错误、鉴权失败、限流或网络问题，确认请求没有因优化逻辑而重复发送。
- 从设置窗口保存后重启，检查方案和开关可正确恢复。

~~~sh
cargo test --locked --test translation_core
cargo test --locked --test preferences -- --ignored --nocapture
~~~

`--check-connection` 会暂时关闭请求优化，只能验证基础连接。验证实际服务商的优化参数时，用单独的测试配置和短文本从主窗口翻译，或查看模拟服务收到的请求。
