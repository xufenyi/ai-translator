pub mod endpoint;

mod output;
mod provider;
mod wire;

use std::{ops::ControlFlow, time::Duration};

use reqwest::{
    Client, Response, StatusCode,
    header::{ACCEPT, AUTHORIZATION, HeaderValue},
};
use serde_json::json;
use thiserror::Error;
use tokio::time::{Instant, timeout, timeout_at};
pub use tokio_util::sync::CancellationToken;
use url::Url;

use crate::{
    prompt::{PromptError, PromptTemplate},
    secrets::{ApiKey, SecretError, SecretStore},
    settings::{Model, Protocol, Provider, Settings},
};

use output::Output;
use provider::Parameter;
use wire::Decoder;

const MAX_ERROR_BODY: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Finish {
    Completed,
    Incomplete(IncompleteReason),
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IncompleteReason {
    OutputLimit,
    ContentFiltered,
    EndWithoutCompletion,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeoutPhase {
    Connect,
    FirstText,
    ReadIdle,
    Total,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpFailure {
    Authentication,
    RateLimit,
    Server,
    Rejected,
}

#[derive(Debug, Error)]
pub enum TranslationError {
    #[error("请先选择可用的服务商和模型")]
    NoModel,
    #[error("当前模型的名称无效")]
    InvalidModel,
    #[error("请先选择目标语言和附加要求")]
    NoMapping,
    #[error("原文为空")]
    BlankInput,
    #[error("请先填写该服务商的 API Key")]
    MissingApiKey,
    #[error(transparent)]
    Endpoint(#[from] endpoint::EndpointError),
    #[error(transparent)]
    Prompt(#[from] PromptError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error("无法初始化 HTTP 客户端")]
    Client,
    #[error("API Key 不能用于请求认证")]
    InvalidAuthorization,
    #[error("与服务商的网络通信失败")]
    Network,
    #[error("翻译请求超时（{0:?}）")]
    Timeout(TimeoutPhase),
    #[error("服务商拒绝了请求（HTTP {status}，{kind:?}）")]
    Http { status: u16, kind: HttpFailure },
    #[error("服务商返回了翻译错误")]
    Service,
    #[error("服务商返回的数据格式无效")]
    MalformedResponse,
    #[error("服务商响应超过解析上限")]
    ResponseLimit,
    #[error("模型没有返回译文")]
    EmptyResponse,
}

pub struct TranslationRequest {
    url: Url,
    protocol: Protocol,
    model: String,
    prompt: String,
    api_key: ApiKey,
    parameter: Option<Parameter>,
}

impl TranslationRequest {
    pub fn from_settings(
        settings: &Settings,
        secrets: &SecretStore,
        source: &str,
    ) -> Result<Self, TranslationError> {
        let (provider, _) = settings.selected_model().ok_or(TranslationError::NoModel)?;
        let key = secrets
            .get(&provider.id)?
            .ok_or(TranslationError::MissingApiKey)?;
        Self::with_key(settings, source, key)
    }

    pub fn with_key(
        settings: &Settings,
        source: &str,
        api_key: ApiKey,
    ) -> Result<Self, TranslationError> {
        if source.trim().is_empty() {
            return Err(TranslationError::BlankInput);
        }
        let (provider, model) = settings.selected_model().ok_or(TranslationError::NoModel)?;
        let (language, addition) = settings
            .selected_mappings()
            .ok_or(TranslationError::NoMapping)?;
        if language.value.trim().is_empty() {
            return Err(TranslationError::NoMapping);
        }
        let prompt = PromptTemplate::parse(&settings.prompt_template)?.render(
            &language.value,
            &addition.value,
            source,
        );
        Self::prepare(provider, model, prompt, api_key)
    }

    fn prepare(
        provider: &Provider,
        model: &Model,
        prompt: String,
        api_key: ApiKey,
    ) -> Result<Self, TranslationError> {
        if !crate::settings::valid_model(model) {
            return Err(TranslationError::InvalidModel);
        }
        let url = endpoint::resolve(&provider.base_url, provider.protocol)?;
        let parameter = provider
            .optimize
            .then(|| Parameter::choose(provider.optimization, provider.protocol, &model.name))
            .flatten();
        Ok(Self {
            url,
            protocol: provider.protocol,
            model: model.name.clone(),
            prompt,
            api_key,
            parameter,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub connect: Duration,
    pub first_text: Duration,
    pub read_idle: Duration,
    pub total: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            first_text: Duration::from_secs(60),
            read_idle: Duration::from_secs(60),
            total: Duration::from_secs(300),
        }
    }
}

/// Stream translations on a Tokio runtime with I/O and time enabled.
#[derive(Clone)]
pub struct TranslationClient {
    remote: Client,
    loopback: Client,
    timeouts: Timeouts,
}

impl TranslationClient {
    pub fn new(timeouts: Timeouts) -> Result<Self, TranslationError> {
        let builder = || {
            Client::builder()
                .connect_timeout(timeouts.connect)
                .read_timeout(timeouts.read_idle)
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
        };
        Ok(Self {
            remote: builder().build().map_err(|_| TranslationError::Client)?,
            loopback: builder()
                .no_proxy()
                .build()
                .map_err(|_| TranslationError::Client)?,
            timeouts,
        })
    }

    /// The caller owns displayed text. Deltas already emitted stay available on cancellation,
    /// truncation or error, and callbacks stop when this future returns.
    pub async fn translate(
        &self,
        request: &TranslationRequest,
        cancel: &CancellationToken,
        mut on_delta: impl FnMut(&str),
    ) -> Result<Finish, TranslationError> {
        let first_text = Instant::now() + self.timeouts.first_text;
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Ok(Finish::Cancelled),
            result = timeout(self.timeouts.total, self.request(request, cancel, first_text, &mut on_delta)) => {
                result.map_err(|_| TranslationError::Timeout(TimeoutPhase::Total))?
            }
        }
    }

    async fn request(
        &self,
        request: &TranslationRequest,
        cancel: &CancellationToken,
        first_text: Instant,
        on_delta: &mut impl FnMut(&str),
    ) -> Result<Finish, TranslationError> {
        use zeroize::Zeroizing;
        let mut auth = {
            let value = Zeroizing::new(format!("Bearer {}", request.api_key.as_str()));
            HeaderValue::from_str(&value).map_err(|_| TranslationError::InvalidAuthorization)?
        };
        auth.set_sensitive(true);
        let client = if endpoint::is_loopback(&request.url) {
            &self.loopback
        } else {
            &self.remote
        };
        let mut parameter = request.parameter;

        loop {
            let mut body = match request.protocol {
                Protocol::Responses => {
                    json!({"model": request.model, "input": request.prompt, "stream": true, "store": false})
                }
                Protocol::ChatCompletions => {
                    json!({"model": request.model, "messages": [{"role":"user", "content":request.prompt}], "stream": true})
                }
            };
            if let Some(parameter) = parameter {
                parameter.add_to(&mut body);
            }
            let mut response = timeout_at(
                first_text,
                client
                    .post(request.url.clone())
                    .header(AUTHORIZATION, auth.clone())
                    .header(ACCEPT, "text/event-stream, application/json")
                    .json(&body)
                    .send(),
            )
            .await
            .map_err(|_| TranslationError::Timeout(TimeoutPhase::FirstText))?
            .map_err(|error| transport_error(&error, TimeoutPhase::FirstText))?;

            let status = response.status();
            if status.is_success() {
                return read_translation(response, request.protocol, cancel, first_text, on_delta)
                    .await;
            }
            if let Some(optimization) = parameter
                && matches!(status.as_u16(), 400 | 422)
            {
                let body = timeout_at(first_text, error_body(&mut response))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default();
                if optimization.rejected(status, &body) {
                    parameter = None;
                    continue;
                }
            }
            return Err(status_error(status));
        }
    }
}

async fn read_translation(
    mut response: Response,
    protocol: Protocol,
    cancel: &CancellationToken,
    first_text: Instant,
    on_delta: &mut impl FnMut(&str),
) -> Result<Finish, TranslationError> {
    let mut decoder = Decoder::default();
    let mut output = Output::new(protocol);

    loop {
        let chunk = if output.has_text() {
            response.chunk().await
        } else {
            timeout_at(first_text, response.chunk())
                .await
                .map_err(|_| TranslationError::Timeout(TimeoutPhase::FirstText))?
        };
        let mut handle = |frame| {
            if cancel.is_cancelled() {
                return Ok(ControlFlow::Break(Finish::Cancelled));
            }
            output.handle(frame, on_delta)
        };
        match chunk {
            Ok(Some(chunk)) => {
                if let ControlFlow::Break(finish) = decoder.push(&chunk, &mut handle)? {
                    return Ok(finish);
                }
            }
            Ok(None) => {
                return match decoder.finish(&mut handle)? {
                    ControlFlow::Break(finish) => Ok(finish),
                    ControlFlow::Continue(()) => {
                        Ok(Finish::Incomplete(IncompleteReason::EndWithoutCompletion))
                    }
                };
            }
            Err(error) if error.is_body() && !error.is_timeout() && output.has_text() => {
                return Ok(Finish::Incomplete(IncompleteReason::EndWithoutCompletion));
            }
            Err(error) => {
                let phase = if output.has_text() {
                    TimeoutPhase::ReadIdle
                } else {
                    TimeoutPhase::FirstText
                };
                return Err(transport_error(&error, phase));
            }
        }
    }
}

async fn error_body(response: &mut Response) -> reqwest::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while bytes.len() < MAX_ERROR_BODY {
        let Some(chunk) = response.chunk().await? else {
            break;
        };
        let count = chunk.len().min(MAX_ERROR_BODY - bytes.len());
        bytes.extend_from_slice(&chunk[..count]);
    }
    Ok(bytes)
}

fn transport_error(error: &reqwest::Error, phase: TimeoutPhase) -> TranslationError {
    if error.is_timeout() {
        TranslationError::Timeout(if error.is_connect() {
            TimeoutPhase::Connect
        } else {
            phase
        })
    } else {
        TranslationError::Network
    }
}

fn status_error(status: StatusCode) -> TranslationError {
    let kind = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => HttpFailure::Authentication,
        StatusCode::TOO_MANY_REQUESTS => HttpFailure::RateLimit,
        status if status.is_server_error() => HttpFailure::Server,
        _ => HttpFailure::Rejected,
    };
    TranslationError::Http {
        status: status.as_u16(),
        kind,
    }
}
