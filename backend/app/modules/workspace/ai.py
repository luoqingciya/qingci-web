"""AI 助手骨架（规划书 10.3）。

设计要点：

- **provider 抽象**：只要实现 :class:`AIProvider` 协议即可替换任意兼容 OpenAI
  协议的模型，业务代码不感知具体厂商；
- **后端统一代理**：API key 只存在于服务端环境变量，前端永远不接触；
- **开关控制**：``AI_ENABLED=false``（默认）时不构造 provider，相关端点统一抛
  ``AI_DISABLED``，前端据此隐藏 AI 入口；
- 提示词构造与结果解析在 :class:`AIService`，便于单测覆盖而不必发起真实请求。

测试通过 :func:`set_provider_override` 注入假 provider，避免依赖外部服务。
"""

from __future__ import annotations

import json
import re
from typing import TYPE_CHECKING, Any, Protocol

from loguru import logger

from app.core.config import settings
from app.core.errors import BizError, ErrorCode

if TYPE_CHECKING:
    import httpx

# 提示词集中在此，便于调整
PARSE_TODO_SYSTEM = (
    "你是一个待办解析助手。请把用户的一句话解析成 JSON，只输出 JSON，不要解释。\n"
    "字段：\n"
    '  "title": 字符串，简洁的任务标题（必填）\n'
    '  "description": 字符串或 null，补充说明\n'
    '  "due_at": ISO 8601 字符串或 null，截止时间\n'
    '  "priority": 0-3 的整数，0 无 1 低 2 中 3 高\n'
    "当前时间是 {now}。"
)

SUMMARIZE_SYSTEM = "你是一个中文写作助手。请用简洁的中文完成用户的要求，不要输出多余解释。"
SUMMARY_INSTRUCTION = "请把下面这段笔记压缩成一句话摘要：\n\n{text}"
REWRITE_INSTRUCTION = "请把下面这段笔记改写得更清晰通顺，保持原意：\n\n{text}"

_JSON_BLOCK = re.compile(r"```(?:json)?\s*([\s\S]*?)```")
_JSON_OBJECT = re.compile(r"\{[\s\S]*\}")


class AIProvider(Protocol):
    """模型提供方抽象。"""

    async def chat(self, messages: list[dict[str, str]], *, temperature: float = 0.2) -> str:
        """发送对话消息，返回模型回复的文本。"""
        ...


class OpenAICompatibleProvider:
    """兼容 OpenAI ``/chat/completions`` 协议的 provider。

    惰性构造并复用单个 ``httpx.AsyncClient``，由 ``app.main`` lifespan 退出时关闭。
    """

    def __init__(
        self,
        *,
        base_url: str,
        api_key: str,
        model: str,
        timeout: float = 30.0,
    ) -> None:
        self._base_url = base_url.rstrip("/")
        self._api_key = api_key
        self._model = model
        self._timeout = timeout
        self._client: httpx.AsyncClient | None = None

    def _get_client(self) -> httpx.AsyncClient:
        import httpx

        if self._client is None or self._client.is_closed:
            self._client = httpx.AsyncClient(timeout=self._timeout)
        return self._client

    async def aclose(self) -> None:
        if self._client is not None and not self._client.is_closed:
            await self._client.aclose()
        self._client = None

    async def chat(self, messages: list[dict[str, str]], *, temperature: float = 0.2) -> str:
        payload: dict[str, Any] = {
            "model": self._model,
            "messages": messages,
            "temperature": temperature,
        }
        try:
            client = self._get_client()
            response = await client.post(
                f"{self._base_url}/chat/completions",
                headers={
                    "Authorization": f"Bearer {self._api_key}",
                    "Content-Type": "application/json",
                },
                json=payload,
            )
            response.raise_for_status()
            data = response.json()
        except Exception as exc:
            logger.warning("AI 上游调用失败: {}", exc)
            raise BizError(ErrorCode.AI_UPSTREAM_ERROR) from exc

        try:
            return str(data["choices"][0]["message"]["content"])
        except (KeyError, IndexError, TypeError) as exc:
            logger.warning("AI 上游返回结构异常: {}", data)
            raise BizError(ErrorCode.AI_UPSTREAM_ERROR) from exc


def _extract_json(raw: str) -> dict[str, Any]:
    """从模型回复里抽出 JSON 对象。

    模型可能把 JSON 包在 ``` 代码块里，或在前后加解释文字，因此先尝试直接解析，
    再依次尝试代码块与首个 ``{...}`` 片段。
    """
    candidates: list[str] = [raw.strip()]
    block = _JSON_BLOCK.search(raw)
    if block:
        candidates.append(block.group(1).strip())
    obj = _JSON_OBJECT.search(raw)
    if obj:
        candidates.append(obj.group(0))

    for candidate in candidates:
        try:
            parsed = json.loads(candidate)
        except json.JSONDecodeError:
            continue
        if isinstance(parsed, dict):
            return parsed
    raise BizError(ErrorCode.AI_UPSTREAM_ERROR, "AI 返回内容无法解析为 JSON")


class AIService:
    """AI 业务封装：构造提示词、调用 provider、解析结果。"""

    def __init__(self, provider: AIProvider | None) -> None:
        self._provider = provider

    @property
    def enabled(self) -> bool:
        return self._provider is not None

    def _require_provider(self) -> AIProvider:
        if self._provider is None:
            raise BizError(ErrorCode.AI_DISABLED)
        return self._provider

    async def _call(self, messages: list[dict[str, str]], *, temperature: float) -> str:
        """统一的 provider 调用入口。

        把**任意** provider 实现的异常归一为 ``AI_UPSTREAM_ERROR``，
        否则第三方 provider 抛出的异常会变成 500，前端拿不到可读提示。
        """
        provider = self._require_provider()
        try:
            return await provider.chat(messages, temperature=temperature)
        except BizError:
            raise
        except Exception as exc:
            logger.warning("AI provider 调用失败: {}", exc)
            raise BizError(ErrorCode.AI_UPSTREAM_ERROR) from exc

    async def parse_todo(self, text: str, *, now_iso: str) -> dict[str, Any]:
        """把自然语言解析成待办字段（规划书 10.1）。"""
        raw = await self._call(
            [
                {
                    "role": "system",
                    "content": PARSE_TODO_SYSTEM.format(now=now_iso),
                },
                {"role": "user", "content": text},
            ],
            temperature=0.1,
        )
        parsed = _extract_json(raw)
        return {
            "title": str(parsed.get("title") or text)[:255],
            "description": parsed.get("description") or None,
            "due_at": parsed.get("due_at") or None,
            "priority": _coerce_priority(parsed.get("priority")),
        }

    async def summarize(self, text: str, *, mode: str = "summary") -> str:
        """笔记摘要或改写（规划书 10.3）。"""
        template = SUMMARY_INSTRUCTION if mode == "summary" else REWRITE_INSTRUCTION
        return await self._call(
            [
                {"role": "system", "content": SUMMARIZE_SYSTEM},
                {"role": "user", "content": template.format(text=text)},
            ],
            temperature=0.3,
        )


def _coerce_priority(value: Any) -> int:
    """把模型给出的优先级归一到 0–3。"""
    try:
        number = int(value)
    except (TypeError, ValueError):
        return 0
    return max(0, min(3, number))


# 测试注入点：设置后 build_ai_service 会直接使用它，绕过配置构造
_provider_override: AIProvider | None = None
_cached_provider: tuple[tuple[str, str, str, float], OpenAICompatibleProvider] | None = None


def set_provider_override(provider: AIProvider | None) -> None:
    """测试用：注入假 provider；传 ``None`` 恢复为按配置构造。"""
    global _provider_override
    _provider_override = provider


def _provider_from_settings() -> AIProvider | None:
    """按配置构造 provider；开关关闭或缺配置时返回 ``None``。"""
    global _cached_provider
    if not settings.AI_ENABLED:
        return None
    if not (settings.AI_API_KEY and settings.AI_BASE_URL and settings.AI_MODEL):
        logger.warning("AI_ENABLED 为 true 但缺少 API_KEY / BASE_URL / MODEL，AI 功能不可用")
        return None
    key = (settings.AI_BASE_URL, settings.AI_API_KEY, settings.AI_MODEL, float(settings.AI_TIMEOUT))
    if _cached_provider is None or _cached_provider[0] != key:
        _cached_provider = (
            key,
            OpenAICompatibleProvider(
                base_url=settings.AI_BASE_URL,
                api_key=settings.AI_API_KEY,
                model=settings.AI_MODEL,
                timeout=settings.AI_TIMEOUT,
            ),
        )
    return _cached_provider[1]


async def close_provider() -> None:
    """应用退出时关闭 AI 客户端连接池。"""
    global _cached_provider
    if _cached_provider is not None:
        _, provider = _cached_provider
        _cached_provider = None
        try:
            await provider.aclose()
        except Exception:  # pragma: no cover - 退出路径，失败无补救意义
            logger.warning("关闭 AI 客户端失败", exc_info=True)


def build_ai_service() -> AIService:
    if _provider_override is not None:
        return AIService(_provider_override)
    return AIService(_provider_from_settings())
