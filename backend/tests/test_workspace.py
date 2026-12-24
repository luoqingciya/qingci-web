"""工作台：待办、笔记与仪表盘（规划书第十章）。"""

from __future__ import annotations

from datetime import timedelta

from fastapi.testclient import TestClient
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.utils import client_day_bounds, utc_now_naive
from app.modules.workspace.models import Note
from tests.auth_helpers import setup_account

TODOS = "/api/ws/todos"
NOTES = "/api/ws/notes"
DASHBOARD = "/api/ws/dashboard"


def _create_todo(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"title": "写周报"}
    payload.update(overrides)
    response = client.post(TODOS, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _create_note(client: TestClient, content: str, **overrides: object) -> dict:
    payload: dict[str, object] = {"content": content}
    payload.update(overrides)
    response = client.post(NOTES, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


# ---------------- 鉴权 ----------------


def test_workspace_endpoints_require_authentication(client: TestClient) -> None:
    assert client.get(TODOS).status_code == 401
    assert client.get(NOTES).status_code == 401
    assert client.get(DASHBOARD).status_code == 401
    assert client.post(TODOS, json={"title": "x"}).status_code == 401


# ---------------- 待办 CRUD ----------------


def test_create_todo_defaults(client: TestClient) -> None:
    setup_account(client)

    todo = _create_todo(client)

    assert todo["title"] == "写周报"
    assert todo["status"] == 0
    assert todo["priority"] == 0
    assert todo["due_at"] is None
    assert todo["overdue"] is False


def test_create_todo_with_due_and_priority(client: TestClient) -> None:
    setup_account(client)
    due = utc_now_naive() + timedelta(days=1)

    todo = _create_todo(client, title="交报告", priority=3, due_at=due.isoformat() + "Z")

    assert todo["priority"] == 3
    assert todo["due_at"].endswith("Z")


def test_create_todo_rejects_bad_priority(client: TestClient) -> None:
    setup_account(client)

    response = client.post(TODOS, json={"title": "x", "priority": 9})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_due_at_with_offset_is_normalised_to_utc(client: TestClient) -> None:
    setup_account(client)

    todo = _create_todo(client, due_at="2026-10-12T18:00:00+08:00")

    # 东八区 18:00 == UTC 10:00
    assert todo["due_at"] == "2026-10-12T10:00:00Z"


def test_update_todo_partial(client: TestClient) -> None:
    setup_account(client)
    todo = _create_todo(client, title="原标题", priority=1)

    body = client.patch(f"{TODOS}/{todo['id']}", json={"title": "新标题"}).json()

    assert body["data"]["title"] == "新标题"
    assert body["data"]["priority"] == 1


def test_update_todo_rejects_empty_payload(client: TestClient) -> None:
    setup_account(client)
    todo = _create_todo(client)

    response = client.patch(f"{TODOS}/{todo['id']}", json={})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_status_transitions(client: TestClient) -> None:
    setup_account(client)
    todo = _create_todo(client)

    for status in (1, 2, 0):
        body = client.patch(f"{TODOS}/{todo['id']}/status", json={"status": status}).json()
        assert body["data"]["status"] == status


def test_status_rejects_out_of_range(client: TestClient) -> None:
    setup_account(client)
    todo = _create_todo(client)

    response = client.patch(f"{TODOS}/{todo['id']}/status", json={"status": 5})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_delete_todo(client: TestClient) -> None:
    setup_account(client)
    todo = _create_todo(client)

    assert client.delete(f"{TODOS}/{todo['id']}").json()["code"] == 0
    assert client.get(f"{TODOS}/{todo['id']}").status_code == 404


def test_missing_todo_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get(f"{TODOS}/999999")

    assert response.status_code == 404
    assert response.json()["code"] == 32001


# ---------------- 待办过滤 ----------------


def test_filter_by_status(client: TestClient) -> None:
    setup_account(client)
    _create_todo(client, title="待办项")
    done = _create_todo(client, title="已完成项")
    client.patch(f"{TODOS}/{done['id']}/status", json={"status": 1})

    body = client.get(TODOS, params={"status": 0}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["title"] == "待办项"


def test_overdue_flag_and_filter(client: TestClient) -> None:
    setup_account(client)
    past = utc_now_naive() - timedelta(hours=1)
    _create_todo(client, title="逾期项", due_at=past.isoformat() + "Z")
    _create_todo(
        client, title="未来项", due_at=(utc_now_naive() + timedelta(days=3)).isoformat() + "Z"
    )

    all_items = client.get(TODOS).json()["data"]["items"]
    overdue = [item for item in all_items if item["overdue"]]
    assert [item["title"] for item in overdue] == ["逾期项"]

    filtered = client.get(TODOS, params={"due": "overdue"}).json()["data"]
    assert filtered["total"] == 1
    assert filtered["items"][0]["title"] == "逾期项"


def test_completed_todo_is_not_overdue(client: TestClient) -> None:
    setup_account(client)
    past = utc_now_naive() - timedelta(hours=1)
    todo = _create_todo(client, due_at=past.isoformat() + "Z")

    client.patch(f"{TODOS}/{todo['id']}/status", json={"status": 1})

    assert client.get(f"{TODOS}/{todo['id']}").json()["data"]["overdue"] is False


def test_due_today_filter(client: TestClient) -> None:
    setup_account(client)
    _create_todo(client, title="今天到期", due_at=utc_now_naive().isoformat() + "Z")
    _create_todo(
        client, title="三天后", due_at=(utc_now_naive() + timedelta(days=3)).isoformat() + "Z"
    )

    body = client.get(TODOS, params={"due": "today", "tz_offset_minutes": 0}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["title"] == "今天到期"


def test_keyword_search(client: TestClient) -> None:
    setup_account(client)
    _create_todo(client, title="写周报")
    _create_todo(client, title="买牛奶")

    body = client.get(TODOS, params={"keyword": "周报"}).json()["data"]

    assert body["total"] == 1


# ---------------- 笔记 ----------------


def test_create_note_extracts_hashtags(client: TestClient) -> None:
    setup_account(client)

    note = _create_note(client, "今天读了 #读书 笔记，还看了 #技术 文章")

    assert note["tags"] == ["读书", "技术"]


def test_explicit_tags_take_precedence(client: TestClient) -> None:
    setup_account(client)

    note = _create_note(client, "正文里的 #忽略 标签", tags=["显式"])

    assert note["tags"] == ["显式"]


def test_note_without_tags(client: TestClient) -> None:
    setup_account(client)

    note = _create_note(client, "没有标签的笔记")

    assert note["tags"] == []


# ---------------- 按标签筛选（规划书 10.2「#标签 自动归类」） ----------------


def test_filter_notes_by_tag(client: TestClient) -> None:
    """标签要能当**入口**用，而不只是显示出来。"""
    setup_account(client)
    _create_note(client, "读了点 #读书 的东西")
    _create_note(client, "写代码 #技术 记录")
    _create_note(client, "两样都占 #读书 #技术")

    body = client.get(NOTES, params={"tag": "读书"}).json()["data"]

    assert body["total"] == 2
    assert all("读书" in note["tags"] for note in body["items"])


def test_filter_notes_by_tag_is_exact_not_substring(client: TestClient) -> None:
    """标签是**精确匹配**：搜「技术」不该命中「技术债」。

    `JSON_CONTAINS` 比的是数组元素是否相等，所以这里天然是精确匹配——
    如果哪天改成 `LIKE`，这条会失败。
    """
    setup_account(client)
    _create_note(client, "关于 #技术债 的思考")
    _create_note(client, "关于 #技术 的思考")

    body = client.get(NOTES, params={"tag": "技术"}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["tags"] == ["技术"]


def test_filter_notes_by_unknown_tag_returns_empty(client: TestClient) -> None:
    setup_account(client)
    _create_note(client, "只有 #读书")

    body = client.get(NOTES, params={"tag": "不存在"}).json()["data"]

    assert body["total"] == 0
    assert body["items"] == []


def test_filter_notes_by_tag_combines_with_keyword(client: TestClient) -> None:
    """标签与关键词是「与」的关系，不是互相覆盖。"""
    setup_account(client)
    _create_note(client, "读书笔记 A #读书")
    _create_note(client, "读书笔记 B #技术")

    body = client.get(NOTES, params={"tag": "读书", "keyword": "笔记"}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["content"].startswith("读书笔记 A")


def test_hashtag_not_confused_by_chinese_punctuation(client: TestClient) -> None:
    setup_account(client)

    note = _create_note(client, "结尾是 #标签，后面还有内容")

    assert note["tags"] == ["标签"]


def test_update_note_reextracts_tags(client: TestClient) -> None:
    setup_account(client)
    note = _create_note(client, "原始 #旧标签")

    body = client.patch(f"{NOTES}/{note['id']}", json={"content": "改后 #新标签"}).json()

    assert body["data"]["tags"] == ["新标签"]


def test_update_note_content_only_keeps_other_fields(client: TestClient) -> None:
    setup_account(client)
    note = _create_note(client, "内容", tags=["固定"])

    body = client.patch(f"{NOTES}/{note['id']}", json={"content": "只改正文"}).json()

    # 只改正文时按新正文重新提取标签（自动归类语义）
    assert body["data"]["content"] == "只改正文"
    assert body["data"]["tags"] == []


def test_update_note_rejects_empty_payload(client: TestClient) -> None:
    setup_account(client)
    note = _create_note(client, "内容")

    response = client.patch(f"{NOTES}/{note['id']}", json={})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_delete_note(client: TestClient) -> None:
    setup_account(client)
    note = _create_note(client, "待删除")

    assert client.delete(f"{NOTES}/{note['id']}").json()["code"] == 0
    assert client.get(f"{NOTES}/{note['id']}").status_code == 404


def test_missing_note_returns_404(client: TestClient) -> None:
    setup_account(client)

    assert client.get(f"{NOTES}/999999").json()["code"] == 32002


async def test_notes_sorted_by_updated_at_desc(client: TestClient, db: AsyncSession) -> None:
    """排序语义用显式时间验证：同一秒内创建/更新无法区分先后（MySQL DATETIME 精度为秒）。"""
    setup_account(client)
    _create_note(client, "先创建的")
    second = _create_note(client, "后创建的")

    # 把「先创建的」的 updated_at 显式设为更晚，验证排序确实按 updated_at
    notes = (await db.execute(select(Note).order_by(Note.id))).scalars().all()
    notes[0].updated_at = utc_now_naive() + timedelta(hours=1)
    await db.commit()

    items = client.get(NOTES).json()["data"]["items"]

    assert [item["id"] for item in items] == [notes[0].id, second["id"]]


# ---------------- 仪表盘 ----------------


def test_dashboard_shape(client: TestClient) -> None:
    setup_account(client)

    body = client.get(DASHBOARD).json()

    assert body["code"] == 0
    data = body["data"]
    assert set(data) >= {
        "recent_posts",
        "recent_shares",
        "todos",
        "notes_count",
        "pending_reviews",
        "generated_at",
    }
    assert data["recent_posts"] == []
    assert data["recent_shares"] == []
    assert data["todos"] == {"pending": 0, "due_today": 0, "overdue": 0}


def test_dashboard_aggregates_across_modules(client: TestClient) -> None:
    setup_account(client)

    # 文章（含草稿）
    client.post("/api/blog/admin/posts", json={"title": "草稿文章", "slug": "draft-a"})
    # 动态
    client.post("/api/share/admin/shares", json={"content": "一条动态"})
    # 待办：一项今日到期（尚未到期）、一项已逾期但仍落在今天、一项无到期时间
    now = utc_now_naive()
    day_start, day_end = client_day_bounds(0, now=now)
    # 取值全部相对「今天」窗口，任何时刻运行都成立——此前「逾期事项」写死
    # now - 2h，在 UTC 零点后两小时内（北京时间上午 10 点前）跑门禁会跨到
    # 昨天，due_today 断言必挂：
    # - 今日事项 = 剩余时段的中点：必然晚于 now 且不超过 day_end；
    # - 逾期事项 = 已过时段的中点：必然早于 now 且不早于 day_start。
    due_later_today = now + (day_end - now) / 2
    overdue_still_today = day_start + (now - day_start) / 2
    _create_todo(client, title="今日事项", due_at=due_later_today.isoformat() + "Z")
    _create_todo(client, title="逾期事项", due_at=overdue_still_today.isoformat() + "Z")
    _create_todo(client, title="未来事项")
    # 笔记
    _create_note(client, "笔记一条")

    data = client.get(DASHBOARD).json()["data"]

    assert [item["title"] for item in data["recent_posts"]] == ["草稿文章"]
    assert [item["content"] for item in data["recent_shares"]] == ["一条动态"]
    assert [item["title"] for item in data["due_tasks"]] == ["逾期事项", "今日事项"]
    assert data["todos"]["pending"] == 3
    assert data["todos"]["due_today"] == 2  # 今日事项 + 已逾期的那项（仍在今天）
    assert data["todos"]["overdue"] == 1
    assert data["notes_count"] == 1
    assert data["pending_reviews"] == 0


def test_dashboard_recent_posts_limited_to_five(client: TestClient) -> None:
    setup_account(client)
    for index in range(7):
        client.post(
            "/api/blog/admin/posts",
            json={"title": f"文章 {index}", "slug": f"post-{index}"},
        )

    data = client.get(DASHBOARD).json()["data"]

    assert len(data["recent_posts"]) == 5
    assert data["drafts_count"] == 7


def test_dashboard_and_todos_reject_out_of_range_tz_offset(client: TestClient) -> None:
    setup_account(client)

    for bad_offset in (-900, 900):
        dash = client.get(DASHBOARD, params={"tz_offset_minutes": bad_offset})
        assert dash.status_code == 400
        assert dash.json()["code"] == 10001

        todos = client.get(TODOS, params={"tz_offset_minutes": bad_offset})
        assert todos.status_code == 400
        assert todos.json()["code"] == 10001


def test_dashboard_due_today_excludes_exact_day_end(client: TestClient) -> None:
    setup_account(client)
    now = utc_now_naive()
    _, day_end = client_day_bounds(0, now=now)
    # 精确落在次日 00:00:00 的待办属于明天，不应计入「今日到期」
    _create_todo(client, title="次日零点", due_at=day_end.isoformat() + "Z")

    data = client.get(DASHBOARD, params={"tz_offset_minutes": 0}).json()["data"]

    assert data["todos"]["pending"] == 1
    assert data["todos"]["due_today"] == 0
