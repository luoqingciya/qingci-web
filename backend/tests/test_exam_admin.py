"""考试后台：CRUD、token、题目导入（规划书 11.2 / 11.9）。"""

from __future__ import annotations

import json
from io import BytesIO

from fastapi.testclient import TestClient
from openpyxl import Workbook

from tests.auth_helpers import setup_account

EXAMS = "/api/exam/exams"


def _create_exam(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"title": "Python 基础练习", "mode": 1}
    payload.update(overrides)
    response = client.post(EXAMS, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _question(**overrides: object) -> dict:
    payload: dict[str, object] = {
        "type": 1,
        "stem": "以下哪个是 Python 的包管理工具？",
        "options": [
            {"key": "A", "text": "pip"},
            {"key": "B", "text": "npm"},
        ],
        "answer": "A",
        "analysis": "pip 是 Python 的包管理工具。",
        "score": 5,
    }
    payload.update(overrides)
    return payload


def _xlsx_bytes(rows: list[list[object]]) -> bytes:
    workbook = Workbook()
    sheet = workbook.active
    sheet.append(
        [
            "type",
            "stem",
            "option_a",
            "option_b",
            "option_c",
            "option_d",
            "answer",
            "analysis",
            "knowledge_tags",
            "score",
        ]
    )
    for row in rows:
        sheet.append(row)
    buffer = BytesIO()
    workbook.save(buffer)
    return buffer.getvalue()


# ---------------- 鉴权 ----------------


def test_exam_admin_endpoints_require_authentication(client: TestClient) -> None:
    assert client.get(EXAMS).status_code == 401
    assert client.post(EXAMS, json={"title": "x"}).status_code == 401
    # 模板端点原先被**刻意放开**（这一行曾断言 200）；现已归入下面的模板鉴权测试


# ---------------- 创建与 token ----------------


def test_create_exam_generates_random_token(client: TestClient) -> None:
    setup_account(client)

    exam = _create_exam(client)

    assert len(exam["token"]) == 20
    assert exam["token"].isalnum()
    assert exam["mode"] == 1
    assert exam["status"] == 0
    assert exam["question_count"] == 0
    assert exam["archived"] is False


def test_create_exam_with_custom_token(client: TestClient) -> None:
    setup_account(client)

    exam = _create_exam(client, token="python-basic")

    assert exam["token"] == "python-basic"


def test_duplicate_token_is_rejected(client: TestClient) -> None:
    setup_account(client)
    _create_exam(client, token="dup-token")

    response = client.post(EXAMS, json={"title": "另一个", "token": "dup-token"})

    assert response.status_code == 409
    assert response.json()["code"] == 33005


def test_invalid_token_format_is_rejected(client: TestClient) -> None:
    setup_account(client)

    # 带空格：字符集不允许
    response = client.post(EXAMS, json={"title": "x", "token": "有 空格"})
    assert response.status_code == 400
    assert response.json()["code"] == 10001

    # 少于 8 位：考生链接统一为长 token，短 token 不可枚举性不够
    response = client.post(EXAMS, json={"title": "x", "token": "short"})
    assert response.status_code == 400
    assert response.json()["code"] == 10001


# ---------------- 分组、归档与删除 ----------------


def test_list_groups(client: TestClient) -> None:
    setup_account(client)
    keep = _create_exam(client, title="保留", token="keep-token")
    archived = _create_exam(client, title="归档", token="archived-token")
    trashed = _create_exam(client, title="回收", token="trash-token")

    client.post(f"{EXAMS}/{archived['id']}/archive", json={"archived": True})
    client.delete(f"{EXAMS}/{trashed['id']}")

    default_group = client.get(EXAMS).json()["data"]
    archived_group = client.get(EXAMS, params={"group": "archived"}).json()["data"]
    trash_group = client.get(EXAMS, params={"group": "trash"}).json()["data"]

    assert [item["id"] for item in default_group["items"]] == [keep["id"]]
    assert [item["id"] for item in archived_group["items"]] == [archived["id"]]
    assert [item["id"] for item in trash_group["items"]] == [trashed["id"]]


def test_running_exam_cannot_be_archived(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})

    response = client.post(f"{EXAMS}/{exam['id']}/archive", json={"archived": True})

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_running_exam_cannot_be_deleted(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})

    response = client.delete(f"{EXAMS}/{exam['id']}")

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_restore_from_trash(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.delete(f"{EXAMS}/{exam['id']}")

    body = client.post(f"{EXAMS}/{exam['id']}/restore").json()

    assert body["code"] == 0
    assert body["data"]["deleted_at"] is None
    assert client.get(EXAMS).json()["data"]["total"] == 1


def test_update_exam_partial(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, title="原标题")

    body = client.patch(f"{EXAMS}/{exam['id']}", json={"title": "新标题", "status": 1}).json()

    assert body["data"]["title"] == "新标题"
    assert body["data"]["status"] == 1


def test_missing_exam_returns_404(client: TestClient) -> None:
    setup_account(client)

    assert client.get(f"{EXAMS}/999999").json()["code"] == 33001


# ---------------- 题目导入（JSON 请求体） ----------------


def test_import_questions_via_json_body(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]}
    ).json()

    assert body["code"] == 0
    assert body["data"] == {"imported": 1, "total": 1}


def test_import_appends_by_default(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]})

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(stem="第二题")]},
    ).json()

    assert body["data"] == {"imported": 1, "total": 2}


def test_import_replace_clears_existing(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]})

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(stem="替换后的题")], "replace": True},
    ).json()

    assert body["data"] == {"imported": 1, "total": 1}
    questions = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"]
    assert [item["stem"] for item in questions] == ["替换后的题"]


def test_import_rejects_choice_without_answer(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(answer=None)]},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_import_rejects_answer_outside_options(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(answer="D")]},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_import_rejects_judge_with_unknown_answer(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(type=3, options=[], answer="大概吧")]},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_import_accepts_judge_equivalents(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions",
        json={"questions": [_question(type=3, options=[], answer="true")]},
    )

    assert response.json()["code"] == 0


# ---------------- 题目导入（文件） ----------------


def test_import_questions_from_json_file(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    payload = json.dumps({"questions": [_question()]}, ensure_ascii=False).encode("utf-8")

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("questions.json", payload, "application/json")},
    ).json()

    assert body["code"] == 0
    assert body["data"]["imported"] == 1


def test_import_questions_from_xlsx(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    data = _xlsx_bytes(
        [
            [
                "单选",
                "以下哪个是 Python 的包管理工具？",
                "pip",
                "npm",
                "",
                "",
                "A",
                "解析",
                "Python,工具",
                5,
            ],
            [
                "多选",
                "以下哪些属于 HTTP 方法？",
                "GET",
                "POST",
                "PUSH",
                "DELETE",
                "A,B,D",
                "解析",
                "网络",
                5,
            ],
            ["判断", "HTTP 是无状态协议。", "", "", "", "", "对", "解析", "网络", 3],
            ["填空", "定义函数用 ____ 关键字。", "", "", "", "", "def", "", "Python", 2],
        ]
    )

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={
            "file": (
                "questions.xlsx",
                data,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )
        },
    ).json()

    assert body["code"] == 0
    assert body["data"]["imported"] == 4

    questions = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"]
    types = [item["type"] for item in questions]
    assert types == [1, 2, 3, 4]
    assert questions[1]["options"][2]["key"] == "C"
    assert questions[3]["answer"] == "def"


def test_xlsx_import_reports_row_number_on_failure(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    data = _xlsx_bytes(
        [
            ["单选", "正常题", "pip", "npm", "", "", "A", "", "", 5],
            # 第 3 行：答案 D 不在选项里
            ["单选", "坏题", "pip", "npm", "", "", "D", "", "", 5],
        ]
    )

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("bad.xlsx", data, "application/octet-stream")},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 33008
    assert "第 3 行" in response.json()["message"]


def test_failed_file_import_rolls_back_entirely(client: TestClient) -> None:
    """导入是事务性的：任一行出错则整体不落库。"""
    setup_account(client)
    exam = _create_exam(client)
    data = _xlsx_bytes(
        [
            ["单选", "正常题", "pip", "npm", "", "", "A", "", "", 5],
            ["单选", "坏题", "pip", "npm", "", "", "D", "", "", 5],
        ]
    )
    client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("bad.xlsx", data, "application/octet-stream")},
    )

    assert client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"] == []


def test_import_rejects_unsupported_extension(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("questions.csv", b"a,b,c", "text/csv")},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 33008


def test_import_rejects_broken_json(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("bad.json", b"{not json", "application/json")},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 33008


def test_xlsx_missing_required_column_is_reported(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    workbook = Workbook()
    sheet = workbook.active
    sheet.append(["stem", "answer"])
    sheet.append(["只有题干", "A"])
    buffer = BytesIO()
    workbook.save(buffer)

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("bad.xlsx", buffer.getvalue(), "application/octet-stream")},
    )

    assert response.status_code == 400
    assert "缺少必需列" in response.json()["message"]


# ---------------- 题目管理 ----------------


def test_admin_question_list_includes_answers(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]})

    questions = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"]

    assert len(questions) == 1
    assert questions[0]["answer"] == "A"
    assert questions[0]["analysis"] == "pip 是 Python 的包管理工具。"
    assert questions[0]["type_label"] == "单选"
    assert questions[0]["score"] == 5.0


def test_delete_question(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]})
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]

    assert client.delete(f"{EXAMS}/{exam['id']}/questions/{question_id}").json()["code"] == 0
    assert client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"] == []


def test_delete_question_from_other_exam_is_rejected(client: TestClient) -> None:
    setup_account(client)
    first = _create_exam(client, token="first-exam")
    second = _create_exam(client, token="second-exam")
    client.post(f"{EXAMS}/{first['id']}/import/questions", json={"questions": [_question()]})
    question_id = client.get(f"{EXAMS}/{first['id']}/questions").json()["data"][0]["id"]

    response = client.delete(f"{EXAMS}/{second['id']}/questions/{question_id}")

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_import_to_missing_exam_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.post(
        "/api/exam/exams/999999/import/questions", json={"questions": [_question()]}
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33001


# ---------------- 模板 ----------------


def test_excel_template_download(client: TestClient) -> None:
    setup_account(client)
    response = client.get("/api/exam/questions/template.xlsx")

    assert response.status_code == 200
    assert response.content[:2] == b"PK"  # xlsx 是 zip


TEMPLATE_URLS = (
    "/api/exam/questions/template.json",
    "/api/exam/questions/template.xlsx",
    "/api/exam/participants/template.xlsx",
)


def test_all_templates_require_authentication(client: TestClient) -> None:
    """三个模板端点都要求登录。

    它们此前全部放开（`include_in_schema=False` 只是不进 API 文档，**不是访问控制**），
    但模板属于后台功能的附属资源，没有理由公开。
    """
    for url in TEMPLATE_URLS:
        assert client.get(url).status_code == 401, url


def test_all_templates_download_when_logged_in(client: TestClient) -> None:
    """登录后必须仍能下载。

    前端是**裸 `<a href>` 直链**（不经过 axios），而鉴权走 cookie——所以加 `CurrentUser`
    不会弄坏下载。这条测试就是防这个回归的。
    """
    setup_account(client)

    for url in TEMPLATE_URLS:
        response = client.get(url)
        assert response.status_code == 200, url
        assert len(response.content) > 0, url


def test_regenerate_token_rotates_link(client: TestClient) -> None:
    """重新生成 token：新链接可用、旧链接立即失效（长 token 政策的存量换链）。"""
    setup_account(client)
    exam = _create_exam(client)  # 存量默认 6 位 token
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})  # 发布，让新链接可访问
    old = exam["token"]

    response = client.post(f"{EXAMS}/{exam['id']}/token/regenerate")
    assert response.json()["code"] == 0
    new = response.json()["data"]["token"]

    assert len(new) == 20
    assert new != old

    client.cookies.clear()
    # 旧 token 立即失效
    assert client.get(f"/api/exam/take/{old}").status_code == 404
    # 新 token 可正常进入
    assert client.get(f"/api/exam/take/{new}").json()["code"] == 0


def test_regenerate_token_requires_authentication(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.cookies.clear()

    response = client.post(f"{EXAMS}/{exam['id']}/token/regenerate")

    assert response.status_code == 401


def test_regenerate_token_unknown_exam_is_404(client: TestClient) -> None:
    setup_account(client)

    response = client.post(f"{EXAMS}/999/token/regenerate")

    assert response.status_code == 404


# ---------------- 单题新增 / 编辑 ----------------


def test_create_single_question(client: TestClient) -> None:
    """后台在线录入单题，不必重传整份 Excel。"""
    setup_account(client)
    exam = _create_exam(client)

    body = client.post(
        f"{EXAMS}/{exam['id']}/questions",
        json={
            "type": 1,
            "stem": "HTTP 状态码 404 表示？",
            "options": [
                {"key": "A", "text": "服务器错误"},
                {"key": "B", "text": "资源不存在"},
            ],
            "answer": "B",
            "analysis": "404 Not Found。",
            "score": 4,
        },
    ).json()

    assert body["code"] == 0
    assert body["data"]["order_no"] == 1
    assert body["data"]["answer"] == "B"
    questions = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"]
    assert len(questions) == 1


def test_created_question_appends_after_existing(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]})

    body = client.post(
        f"{EXAMS}/{exam['id']}/questions",
        json={"type": 3, "stem": "HTTP 是无状态协议。", "answer": "对", "score": 2},
    ).json()

    assert body["data"]["order_no"] == 2


def test_update_question_stem_and_analysis(client: TestClient) -> None:
    """错字修正：题干与解析随时可改，不影响判分。"""
    setup_account(client)
    exam = _create_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/import/questions", json={"questions": [_question()]})
    question = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]

    body = client.put(
        f"{EXAMS}/{exam['id']}/questions/{question['id']}",
        json={
            "type": 1,
            "stem": "以下哪个是 Python 的包管理工具？（改）",
            "options": question["options"],
            "answer": "A",
            "analysis": "解析已补充。",
            "score": 5,
        },
    ).json()

    assert body["code"] == 0
    assert body["data"]["stem"].endswith("（改）")
    assert body["data"]["analysis"] == "解析已补充。"


def test_update_question_from_other_exam_is_rejected(client: TestClient) -> None:
    setup_account(client)
    first = _create_exam(client, token="first-exam")
    second = _create_exam(client, token="second-exam")
    client.post(f"{EXAMS}/{first['id']}/import/questions", json={"questions": [_question()]})
    question = client.get(f"{EXAMS}/{first['id']}/questions").json()["data"][0]

    response = client.put(
        f"{EXAMS}/{second['id']}/questions/{question['id']}",
        json={"type": 1, "stem": "x", "options": question["options"], "answer": "A", "score": 5},
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33001


# ---------------- 导入的安全上限 ----------------


def test_xlsm_file_is_rejected(client: TestClient) -> None:
    """宏启用工作簿一律不收：我们从不执行宏，也没理由转发别人的宏载体。"""
    setup_account(client)
    exam = _create_exam(client)
    data = _xlsx_bytes([["单选", "题干", "甲", "乙", None, None, "A", None, None, 5]])

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={
            "file": (
                "questions.xlsm",
                data,
                "application/vnd.ms-excel.sheet.macroEnabled.12",
            )
        },
    ).json()

    assert body["code"] == 33008
    assert ".xlsm" in body["message"]


def test_xlsx_decompression_bomb_is_rejected(client: TestClient, monkeypatch) -> None:
    """xlsx 是 ZIP：解压后体积必须设上限，否则几 KB 能解出几个 GB。"""
    from app.modules.exam import importers

    monkeypatch.setattr(importers, "MAX_XLSX_UNCOMPRESSED_BYTES", 10)
    setup_account(client)
    exam = _create_exam(client)
    data = _xlsx_bytes([["单选", "题干", "甲", "乙", None, None, "A", None, None, 5]])

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={
            "file": (
                "questions.xlsx",
                data,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )
        },
    ).json()

    assert body["code"] == 33008
    assert "解压后过大" in body["message"]


def test_question_row_cap_is_enforced(client: TestClient, monkeypatch) -> None:
    """单次导入行数要有上限，否则一张几十万行的表会把 worker 锁死。"""
    from app.modules.exam import importers

    monkeypatch.setattr(importers, "MAX_QUESTION_ROWS", 1)
    setup_account(client)
    exam = _create_exam(client)
    data = _xlsx_bytes(
        [
            ["单选", "第一题", "甲", "乙", None, None, "A", None, None, 5],
            ["单选", "第二题", "甲", "乙", None, None, "A", None, None, 5],
        ]
    )

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={
            "file": (
                "questions.xlsx",
                data,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )
        },
    ).json()

    assert body["code"] == 33008
    assert "最多导入 1 道题" in body["message"]


def test_file_import_over_500_questions_returns_400_not_500(client: TestClient) -> None:
    """JSON 导入超过 500 题时，应返回业务校验错误而非未捕获 Pydantic ValidationError 500。"""
    import json

    setup_account(client)
    exam = _create_exam(client)
    items = [
        {
            "type": 1,
            "stem": f"第{i}题",
            "options": [{"key": "A", "text": "对"}, {"key": "B", "text": "错"}],
            "answer": "A",
            "score": 1,
        }
        for i in range(501)
    ]

    response = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={"file": ("many.json", json.dumps(items).encode("utf-8"), "application/json")},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 33008
