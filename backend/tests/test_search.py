"""搜索与索引同步（规划书第十二章）。

用内存假引擎覆盖服务层逻辑：聚合分组、类型过滤、**题目按考试隔离**、
写入钩子是否真的被触发、重建与状态接口、以及各种降级路径。

真实 Meilisearch 的行为（分词、过滤语法、任务轮询）由
``tests/test_search_meili.py`` 用真引擎验证——假引擎只保证服务层逻辑正确，
不能替代对引擎语义的验证。
"""

from __future__ import annotations

import pytest
from fastapi.testclient import TestClient

from app.modules.search import indexes
from app.modules.search.provider import set_provider_override
from tests.auth_helpers import setup_account
from tests.search_helpers import FakeSearchProvider
from tests.test_blog_posts import _create, _publish
from tests.test_exam_admin import EXAMS, _create_exam, _question
from tests.test_exam_mode import _import_questions, _setup_exam

SEARCH = "/api/search"


# ---------------- 开关与降级 ----------------


def test_search_unavailable_when_disabled(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    """未启用搜索时给明确的业务错误，而不是 500 或空结果。"""
    from app.core.config import settings

    set_provider_override(None)
    monkeypatch.setattr(settings, "MEILI_ENABLED", False)

    response = client.get(SEARCH, params={"q": "任意"})

    assert response.status_code == 503
    assert response.json()["code"] == 34001


def test_status_reports_disabled(client: TestClient, monkeypatch: pytest.MonkeyPatch) -> None:
    from app.core.config import settings

    setup_account(client)
    set_provider_override(None)
    monkeypatch.setattr(settings, "MEILI_ENABLED", False)

    body = client.get(f"{SEARCH}/status").json()

    assert body["code"] == 0
    assert body["data"] == {"enabled": False, "available": False}


def test_status_reports_index_document_counts(
    client: TestClient, search: FakeSearchProvider
) -> None:
    setup_account(client)
    post = _create(client, title="统计文章", content="正文")
    _publish(client, post["id"])

    body = client.get(f"{SEARCH}/status").json()

    assert body["data"]["enabled"] is True
    assert body["data"]["available"] is True
    assert body["data"]["indexes"][indexes.POSTS_INDEX]["number_of_documents"] == 1


def test_search_error_becomes_business_error_not_500(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """引擎挂了要返回业务错误：搜索是锦上添花，坏了不该显示「服务端错误」。"""
    search.broken = True

    response = client.get(SEARCH, params={"q": "任意"})

    assert response.status_code == 503
    assert response.json()["code"] == 34001


def test_index_failure_does_not_break_publishing(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """索引写失败不能影响发文——这是「搜索是可选功能」的底线。"""
    setup_account(client)
    search.broken = True
    post = _create(client, title="照样能发", content="正文")

    body = _publish(client, post["id"])

    assert body["status"] == 1


# ---------------- 参数校验 ----------------


def test_blank_query_is_rejected(client: TestClient) -> None:
    response = client.get(SEARCH, params={"q": "   "})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_question_search_requires_exam_token(client: TestClient) -> None:
    """考题必须限定在某场考试内，否则等于把别人的卷子搜出来。"""
    response = client.get(SEARCH, params={"q": "Python", "type": "question"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001
    assert "exam_token" in response.json()["message"]


# ---------------- 文章检索 ----------------


def test_published_post_is_searchable(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    post = _create(client, title="青瓷与诗", content="青瓷是一种颜色。")
    _publish(client, post["id"])

    body = client.get(SEARCH, params={"q": "青瓷"}).json()

    assert body["code"] == 0
    groups = body["data"]["groups"]
    assert len(groups) == 1
    assert groups[0]["type"] == "post"
    assert groups[0]["items"][0]["title"] == "青瓷与诗"
    assert groups[0]["items"][0]["slug"] == post["slug"]


def test_draft_is_not_indexed(client: TestClient, search: FakeSearchProvider) -> None:
    """草稿进了索引就等于把未完成的内容放到了公网搜索里。"""
    setup_account(client)
    _create(client, title="还没写完", content="半成品")

    assert search.ids(indexes.POSTS_INDEX) == set()
    assert client.get(SEARCH, params={"q": "半成品"}).json()["data"]["total"] == 0


def test_unpublishing_removes_post_from_index(
    client: TestClient, search: FakeSearchProvider
) -> None:
    setup_account(client)
    post = _create(client, title="先发后撤", content="正文")
    _publish(client, post["id"])
    assert search.ids(indexes.POSTS_INDEX) == {str(post["id"])}

    _publish(client, post["id"], status=0)

    assert search.ids(indexes.POSTS_INDEX) == set()
    assert client.get(SEARCH, params={"q": "先发后撤"}).json()["data"]["total"] == 0


def test_deleting_post_removes_it_from_index(
    client: TestClient, search: FakeSearchProvider
) -> None:
    setup_account(client)
    post = _create(client, title="待删除文章", content="正文")
    _publish(client, post["id"])

    client.delete(f"/api/blog/admin/posts/{post['id']}")

    assert search.ids(indexes.POSTS_INDEX) == set()


def test_updating_post_refreshes_index(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    post = _create(client, title="旧标题", content="正文")
    _publish(client, post["id"])

    client.patch(f"/api/blog/admin/posts/{post['id']}", json={"title": "新标题"})

    document = search.get(indexes.POSTS_INDEX, str(post["id"]))
    assert document is not None
    assert document["title"] == "新标题"


def test_post_document_carries_taxonomy(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "随笔"}).json()["data"]
    category = client.post("/api/blog/admin/categories", json={"name": "杂记"}).json()["data"]
    post = _create(
        client,
        title="带分类与标签",
        content="正文",
        tag_ids=[tag["id"]],
        category_id=category["id"],
    )
    _publish(client, post["id"])

    document = search.get(indexes.POSTS_INDEX, str(post["id"]))

    assert document is not None
    assert document["tags"] == ["随笔"]
    assert document["category_name"] == "杂记"
    assert document["status"] == 1
    assert document["published_ts"] > 0


def test_search_only_returns_published_posts(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """即使索引里混进了草稿（历史脏数据），检索也要按 status 过滤掉。"""
    setup_account(client)
    post = _create(client, title="被下架的文章", content="正文")
    _publish(client, post["id"])
    # 模拟脏数据：绕过同步直接塞一份草稿状态的文档
    search.documents[indexes.POSTS_INDEX][str(post["id"])]["status"] = 0

    assert client.get(SEARCH, params={"q": "被下架"}).json()["data"]["total"] == 0


# ---------------- 题目检索 ----------------


def _exam_with_questions(client: TestClient, title: str, stems: list[str]) -> dict:
    exam = _create_exam(client, title=title, mode=2)
    _import_questions(
        client,
        exam["id"],
        [_question(stem=stem, answer="A", score=5, knowledge_tags=["Python"]) for stem in stems],
    )
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    return exam


def test_questions_are_indexed_on_import(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    exam = _exam_with_questions(client, "题目索引考试", ["Python 的包管理工具是？"])

    documents = search.documents[indexes.QUESTIONS_INDEX]
    assert len(documents) == 1
    document = next(iter(documents.values()))
    assert document["exam_id"] == exam["id"]
    assert document["exam_title"] == "题目索引考试"
    assert document["knowledge_tags"] == ["Python"]


def test_question_document_never_contains_answers(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """索引里绝不能出现答案与解析——那是考生最想拿到的两个字段。"""
    setup_account(client)
    _exam_with_questions(client, "保密考试", ["机密题干"])

    document = next(iter(search.documents[indexes.QUESTIONS_INDEX].values()))

    assert "answer" not in document
    assert "analysis" not in document


def test_question_search_is_scoped_to_the_exam(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """两场考试都有「Python」相关题目，按 token 检索只能看到自己那场。"""
    setup_account(client)
    first = _exam_with_questions(client, "第一场", ["Python 基础题"])
    second = _exam_with_questions(client, "第二场", ["Python 进阶题"])

    body = client.get(
        SEARCH, params={"q": "Python", "type": "question", "exam_token": first["token"]}
    ).json()

    items = body["data"]["groups"][0]["items"]
    assert len(items) == 1
    assert items[0]["stem"] == "Python 基础题"
    assert items[0]["exam_id"] == first["id"]
    assert items[0]["exam_id"] != second["id"]


def test_question_search_on_unpublished_exam_is_rejected(client: TestClient) -> None:
    """未开放的考试连考生入口都进不去，自然也不该能搜到它的题目。"""
    setup_account(client)
    exam = _create_exam(client, title="未开放考试", mode=2)
    _import_questions(client, exam["id"], [_question(stem="隐藏题目", answer="A")])

    response = client.get(
        SEARCH, params={"q": "隐藏", "type": "question", "exam_token": exam["token"]}
    )

    assert response.status_code == 403
    assert response.json()["code"] == 33003


def test_question_search_with_unknown_token_returns_404(client: TestClient) -> None:
    response = client.get(SEARCH, params={"q": "x", "type": "question", "exam_token": "nosuch"})

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_deleting_question_removes_it_from_index(
    client: TestClient, search: FakeSearchProvider
) -> None:
    setup_account(client)
    exam = _exam_with_questions(client, "删除题目考试", ["会被删掉的题"])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]

    client.delete(f"{EXAMS}/{exam['id']}/questions/{question_id}")

    assert search.ids(indexes.QUESTIONS_INDEX) == set()


def test_reimport_with_replace_leaves_no_zombie_documents(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """整场重推而不是单题推送，否则 replace 之后旧题会留在索引里。"""
    setup_account(client)
    exam = _exam_with_questions(client, "替换导入考试", ["旧题一", "旧题二"])

    _import_questions(client, exam["id"], [_question(stem="新题", answer="A")])
    # 上面的 import_questions 是「追加」；这里模拟 replace
    client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(stem="唯一新题", answer="A")], "replace": True},
    )

    documents = search.documents[indexes.QUESTIONS_INDEX]
    stems = {doc["stem"] for doc in documents.values()}
    assert stems == {"唯一新题"}


def test_trashing_exam_removes_its_questions_from_index(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """考试进了回收站就不再开放，题目不该还能被搜到。"""
    setup_account(client)
    exam = _exam_with_questions(client, "进回收站考试", ["回收站里的题"])
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})
    assert search.ids(indexes.QUESTIONS_INDEX) == {next(iter(search.ids(indexes.QUESTIONS_INDEX)))}

    client.delete(f"{EXAMS}/{exam['id']}")

    assert search.ids(indexes.QUESTIONS_INDEX) == set()


def test_restoring_exam_reindexes_questions(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    exam = _exam_with_questions(client, "还原考试", ["还原后的题"])
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})
    client.delete(f"{EXAMS}/{exam['id']}")
    assert search.ids(indexes.QUESTIONS_INDEX) == set()

    client.post(f"{EXAMS}/{exam['id']}/restore")

    assert len(search.ids(indexes.QUESTIONS_INDEX)) == 1


def test_purging_exam_removes_its_questions_from_index(
    client: TestClient, search: FakeSearchProvider
) -> None:
    setup_account(client)
    exam = _exam_with_questions(client, "彻底删除考试", ["会被彻底删掉的题"])
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})
    client.delete(f"{EXAMS}/{exam['id']}")

    client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": exam["title"]})

    assert search.ids(indexes.QUESTIONS_INDEX) == set()


def test_hit_prefers_highlighted_title(client: TestClient, search: FakeSearchProvider) -> None:
    """标题要带上引擎给的高亮标记，否则「命中在哪里」看不出来。

    假引擎不做高亮，这里直接往索引里塞一份带 ``_formatted`` 的文档，
    验证的是服务层「优先取 _formatted」这条规则。
    """
    setup_account(client)
    search.documents.setdefault(indexes.POSTS_INDEX, {})["9"] = {
        "id": "9",
        "title": "青瓷与诗",
        "status": 1,
        "slug": "qingci",
        "_formatted": {"title": "<em>青瓷</em>与诗", "content": "关于<em>青瓷</em>的随笔"},
    }

    hit = client.get(SEARCH, params={"q": "青瓷"}).json()["data"]["groups"][0]["items"][0]

    assert hit["title"] == "<em>青瓷</em>与诗"
    assert hit["snippet"] == "关于<em>青瓷</em>的随笔"


def test_hit_falls_back_to_plain_title(client: TestClient, search: FakeSearchProvider) -> None:
    """引擎没给高亮时退回纯文本，不能变成空标题。"""
    setup_account(client)
    search.documents.setdefault(indexes.POSTS_INDEX, {})["9"] = {
        "id": "9",
        "title": "没有高亮",
        "status": 1,
        "slug": "plain",
    }

    hit = client.get(SEARCH, params={"q": "没有高亮"}).json()["data"]["groups"][0]["items"][0]

    assert hit["title"] == "没有高亮"


# ---------------- 分享索引开关 ----------------


def test_share_is_not_indexed_by_default(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    client.post("/api/share/admin/shares", json={"content": "今天天气不错"})

    assert search.ids(indexes.SHARES_INDEX) == set()


def test_share_is_indexed_when_enabled(
    client: TestClient, search: FakeSearchProvider, monkeypatch: pytest.MonkeyPatch
) -> None:
    from app.core.config import settings

    setup_account(client)
    monkeypatch.setattr(settings, "SEARCH_INDEX_SHARES", True)

    client.post("/api/share/admin/shares", json={"content": "今天天气不错"})

    assert len(search.ids(indexes.SHARES_INDEX)) == 1
    body = client.get(SEARCH, params={"q": "天气"}).json()
    types = [group["type"] for group in body["data"]["groups"]]
    assert "share" in types


def test_deleting_share_removes_it_when_enabled(
    client: TestClient, search: FakeSearchProvider, monkeypatch: pytest.MonkeyPatch
) -> None:
    from app.core.config import settings

    setup_account(client)
    monkeypatch.setattr(settings, "SEARCH_INDEX_SHARES", True)
    share = client.post("/api/share/admin/shares", json={"content": "会被删掉"}).json()["data"]

    client.delete(f"/api/share/admin/shares/{share['id']}")

    assert search.ids(indexes.SHARES_INDEX) == set()


# ---------------- 分组与限制 ----------------


def test_groups_are_omitted_when_empty(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    post = _create(client, title="只有这一篇", content="正文")
    _publish(client, post["id"])

    body = client.get(SEARCH, params={"q": "这一篇"}).json()

    assert [group["type"] for group in body["data"]["groups"]] == ["post"]


def test_limit_is_clamped_to_max(client: TestClient, search: FakeSearchProvider) -> None:
    response = client.get(SEARCH, params={"q": "x", "limit": 999})

    # 超过上限由 FastAPI 的查询参数校验拦下
    assert response.status_code in (400, 422)


def test_limit_is_applied(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    for index in range(3):
        post = _create(client, title=f"同题文章 {index}", content="共同关键词")
        _publish(client, post["id"])

    body = client.get(SEARCH, params={"q": "共同关键词", "limit": 2}).json()

    assert body["data"]["groups"][0]["total"] == 2


def test_kind_filters_out_other_types(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    post = _create(client, title="Python 随笔", content="正文")
    _publish(client, post["id"])

    body = client.get(SEARCH, params={"q": "Python", "type": "post"}).json()

    assert [group["type"] for group in body["data"]["groups"]] == ["post"]


def test_search_works_for_the_same_keyword_across_groups(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """type=all 时文章与题目各自成组，互不干扰。"""
    setup_account(client)
    post = _create(client, title="Python 学习笔记", content="正文")
    _publish(client, post["id"])
    exam = _exam_with_questions(client, "Python 考试", ["Python 是什么"])

    body = client.get(SEARCH, params={"q": "Python", "exam_token": exam["token"]}).json()

    types = [group["type"] for group in body["data"]["groups"]]
    assert types == ["post", "question"]
    assert body["data"]["total"] == 2


# ---------------- 重建 ----------------


def test_rebuild_requires_login(client: TestClient) -> None:
    assert client.post(f"{SEARCH}/rebuild").status_code == 401


def test_rebuild_reindexes_everything(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    post = _create(client, title="重建用文章", content="正文")
    _publish(client, post["id"])
    exam = _exam_with_questions(client, "重建用考试", ["重建用题目"])
    # 制造脏数据：手动清空，模拟索引丢失
    search.documents.clear()

    body = client.post(f"{SEARCH}/rebuild").json()

    assert body["code"] == 0
    assert body["data"]["documents"][indexes.POSTS_INDEX] == 1
    assert body["data"]["documents"][indexes.QUESTIONS_INDEX] == 1
    assert indexes.POSTS_INDEX in body["data"]["indexes"]
    assert search.get(indexes.POSTS_INDEX, str(post["id"])) is not None
    assert len(search.ids(indexes.QUESTIONS_INDEX)) == 1
    assert exam["id"] == next(iter(search.documents[indexes.QUESTIONS_INDEX].values()))["exam_id"]


def test_rebuild_skips_drafts(client: TestClient, search: FakeSearchProvider) -> None:
    setup_account(client)
    _create(client, title="草稿不该被重建进去", content="正文")

    body = client.post(f"{SEARCH}/rebuild").json()

    assert body["data"]["documents"][indexes.POSTS_INDEX] == 0
    assert search.ids(indexes.POSTS_INDEX) == set()


def test_rebuild_clears_stale_documents(client: TestClient, search: FakeSearchProvider) -> None:
    """先清空再重推：否则已删除文章的文档会一直留在索引里。"""
    setup_account(client)
    post = _create(client, title="将被删除", content="正文")
    _publish(client, post["id"])
    client.delete(f"/api/blog/admin/posts/{post['id']}")
    # 手动塞回一份僵尸文档
    search.documents[indexes.POSTS_INDEX][str(post["id"])] = {"id": str(post["id"]), "status": 1}

    client.post(f"{SEARCH}/rebuild")

    assert search.ids(indexes.POSTS_INDEX) == set()


def test_rebuild_includes_shares_when_enabled(
    client: TestClient, search: FakeSearchProvider, monkeypatch: pytest.MonkeyPatch
) -> None:
    from app.core.config import settings

    setup_account(client)
    monkeypatch.setattr(settings, "SEARCH_INDEX_SHARES", True)
    client.post("/api/share/admin/shares", json={"content": "动态内容"})

    body = client.post(f"{SEARCH}/rebuild").json()

    assert body["data"]["documents"][indexes.SHARES_INDEX] == 1


def test_rebuild_unavailable_when_disabled(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    from app.core.config import settings

    setup_account(client)
    set_provider_override(None)
    monkeypatch.setattr(settings, "MEILI_ENABLED", False)

    response = client.post(f"{SEARCH}/rebuild")

    assert response.status_code == 503
    assert response.json()["code"] == 34001


# ---------------- 与考生端的衔接 ----------------


def test_exam_take_flow_still_works_with_search_enabled(
    client: TestClient, search: FakeSearchProvider
) -> None:
    """搜索接入不应影响考试主流程。"""
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    started = client.post(
        f"/api/exam/take/{exam['token']}/start",
        json={"name": "张三", "student_no": "20260001", "consent": True},
    ).json()

    assert started["code"] == 0
    assert len(started["data"]["questions"]) == 2
