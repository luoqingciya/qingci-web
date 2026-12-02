"""考试模块路由（规划书第十一章）。

P6a 覆盖：考试 CRUD、题目导入与管理、刷题模式（凭 token 公开访问）。
P6b 覆盖：名单、时限、提交判分、人工评判、成绩查询。
P7a 覆盖：环境采集、切屏事件、屏幕抓拍、实时监控面板。

**答案不下发**：`/take/{token}/questions` 返回的题目不含答案与解析，
只有 `/take/{token}/check` 判题时才返回，避免考生从前端直接拿到答案。

监控相关端点放在 ``proctor_router`` 里，末尾统一挂进来。
"""

from __future__ import annotations

import json
from io import BytesIO
from typing import Annotated, Any

from fastapi import APIRouter, BackgroundTasks, File, Query, Request, UploadFile
from fastapi.responses import Response
from openpyxl import Workbook

from app.core.config import settings
from app.core.pagination import PageDep, page_response
from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.exam import (
    proctor_router,
    service,
    stats_router,
    submission_service,
    wrongbook_service,
)
from app.modules.exam import repository as repo
from app.modules.exam.schemas import (
    ExamCreate,
    ExamPurgeRequest,
    ExamUpdate,
    JudgeRequest,
    QuestionImportRequest,
    QuestionIn,
    SaveAnswerRequest,
    ScoreAnswerRequest,
    StartExamRequest,
    SubmitExamRequest,
    WrongBookReviewRequest,
)
from app.modules.notify import service as notify_service
from app.modules.search import service as search_service
from app.modules.upload import service as upload_service

router = APIRouter(prefix="/exam", tags=["exam"])

#: 导入文件（题目 / 考生名单）体积上限，避免超大包直接撑爆内存
MAX_IMPORT_BYTES = 10 * 1024 * 1024

#: Excel 模板表头（与 importers 的解析列一致）
_TEMPLATE_HEADER = [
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
_TEMPLATE_SAMPLE_ROWS: list[list[Any]] = [
    [
        "单选",
        "以下哪个是 Python 的包管理工具？",
        "pip",
        "npm",
        "gem",
        "",
        "A",
        "pip 是 Python 的包管理工具。",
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
        "PUSH 不是 HTTP 方法。",
        "网络",
        5,
    ],
    ["判断", "HTTP 是无状态协议。", "", "", "", "", "对", "HTTP 本身不保存状态。", "网络", 3],
    ["填空", "Python 中定义函数使用 ____ 关键字。", "", "", "", "", "def", "", "Python", 2],
]


# ---------------- 模板 ----------------
#
# 模板是**后台功能**的附属资源（导入题目/名单时下载参照），因此同样要求登录。
# 此前这三个端点漏了 `CurrentUser`，任何人都能直接下载——注意 `include_in_schema=False`
# 只是「不进 API 文档」，**不是访问控制**，两者容易混为一谈。


@router.get("/questions/template.json", include_in_schema=False)
async def download_json_template(user: CurrentUser) -> Response:
    """JSON 题目模板，供作者参照格式。"""
    sample = {
        "questions": [
            {
                "type": 1,
                "stem": "以下哪个是 Python 的包管理工具？",
                "options": [
                    {"key": "A", "text": "pip"},
                    {"key": "B", "text": "npm"},
                ],
                "answer": "A",
                "analysis": "pip 是 Python 的包管理工具。",
                "knowledge_tags": ["Python"],
                "score": 5,
            }
        ]
    }
    return Response(
        json.dumps(sample, ensure_ascii=False, indent=2),
        media_type="application/json",
        headers={"Content-Disposition": 'attachment; filename="questions-template.json"'},
    )


@router.get("/questions/template.xlsx", include_in_schema=False)
async def download_excel_template(user: CurrentUser) -> Response:
    """Excel 题目模板，含表头与示例行。"""
    workbook = Workbook()
    sheet = workbook.active
    sheet.title = "questions"
    sheet.append(_TEMPLATE_HEADER)
    for row in _TEMPLATE_SAMPLE_ROWS:
        sheet.append(row)

    buffer = BytesIO()
    workbook.save(buffer)
    return Response(
        buffer.getvalue(),
        media_type=("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        headers={"Content-Disposition": 'attachment; filename="questions-template.xlsx"'},
    )


@router.get("/participants/template.xlsx", include_in_schema=False)
async def download_participant_template(user: CurrentUser) -> Response:
    """考生名单模板（中文表头，与导入解析的别名一致）。"""
    workbook = Workbook()
    sheet = workbook.active
    sheet.title = "participants"
    sheet.append(["姓名", "学号"])
    sheet.append(["张三", "20260001"])
    sheet.append(["李四", "20260002"])

    buffer = BytesIO()
    workbook.save(buffer)
    return Response(
        buffer.getvalue(),
        media_type=("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        headers={"Content-Disposition": 'attachment; filename="participants-template.xlsx"'},
    )


# ---------------- 考试 CRUD（需登录） ----------------


@router.get("/exams", summary="考试列表（按分组）")
async def list_exams(
    params: PageDep,
    user: CurrentUser,
    db: DbSession,
    group: Annotated[
        str, Query(description="default 默认 / archived 已归档 / trash 回收站")
    ] = repo.GROUP_DEFAULT,
) -> dict[str, Any]:
    items, total = await service.list_exams(db, params, group=group)
    return page_response(items, total, params)


@router.post("/exams", status_code=201, summary="创建考试 / 刷题")
async def create_exam(
    body: ExamCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.create_exam(db, body))


@router.get("/exams/{exam_id}", summary="考试详情")
async def get_exam(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.get_exam(db, exam_id))


@router.patch("/exams/{exam_id}", summary="更新考试")
async def update_exam(
    exam_id: int,
    body: ExamUpdate,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    updated = await service.update_exam(db, exam_id, body)
    if body.title is not None:
        search_service.schedule_question_sync(background, exam_id)
    return ok(updated)


@router.post("/exams/{exam_id}/archive", summary="归档 / 取消归档")
async def archive_exam(
    exam_id: int,
    body: dict[str, bool],
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.set_archived(db, exam_id, bool(body.get("archived", True))))


@router.post(
    "/exams/{exam_id}/token/regenerate", summary="重新生成考生入口 token（旧链接立即失效）"
)
async def regenerate_token(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.regenerate_token(db, exam_id))


@router.post("/exams/{exam_id}/restore", summary="从回收站还原")
async def restore_exam(
    exam_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.restore_exam(db, exam_id)
    search_service.schedule_question_sync(background, exam_id)
    return ok(data)


@router.delete("/exams/{exam_id}", summary="移入回收站（软删除，可还原）")
async def delete_exam(
    exam_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
    confirm: Annotated[bool, Query(description="有待评判答卷时需显式确认为 true")] = False,
) -> dict[str, Any]:
    data = await service.soft_delete_exam(db, exam_id, confirm=confirm)
    # 进了回收站就不再开放，题目不该还能被搜到
    search_service.schedule_exam_questions_drop(background, exam_id)
    return ok(data)


@router.get("/exams/{exam_id}/purge-preview", summary="彻底删除前的数据量预览")
async def purge_preview(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.purge_preview(db, exam_id))


@router.post("/exams/{exam_id}/purge", summary="彻底删除（不可逆，需输入标题确认）")
async def purge_exam(
    exam_id: int,
    body: ExamPurgeRequest,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.purge_exam(db, exam_id, title=body.title)
    search_service.schedule_exam_questions_drop(background, exam_id)
    return ok(data)


# ---------------- 题目（需登录） ----------------


@router.post("/exams/{exam_id}/import/questions", summary="导入题目（JSON 请求体）")
async def import_questions(
    exam_id: int,
    body: QuestionImportRequest,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.import_questions(db, exam_id, body)
    # 整场重推：导入可能带 replace，单题粒度会留下已删题的僵尸文档
    search_service.schedule_question_sync(background, exam_id)
    return ok(data)


@router.post("/exams/{exam_id}/import/questions/file", summary="导入题目（JSON / Excel 文件）")
async def import_questions_file(
    exam_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
    file: Annotated[UploadFile, File(description=".json 或 .xlsx")],
    replace: Annotated[bool, Query(description="是否先清空已有题目")] = False,
) -> dict[str, Any]:
    data = await upload_service.read_limited(file, MAX_IMPORT_BYTES)
    result = await service.import_questions_from_file(
        db, exam_id, filename=file.filename, data=data, replace=replace
    )
    search_service.schedule_question_sync(background, exam_id)
    return ok(result)


@router.get("/exams/{exam_id}/questions", summary="题目列表（含答案）")
async def list_exam_questions(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.list_exam_questions(db, exam_id))


@router.post("/exams/{exam_id}/questions", summary="新增单题（后台在线录入）")
async def create_exam_question(
    exam_id: int,
    body: QuestionIn,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.create_exam_question(db, exam_id, body)
    search_service.schedule_question_sync(background, exam_id)
    return ok(data)


@router.put("/exams/{exam_id}/questions/{question_id}", summary="编辑单题")
async def update_exam_question(
    exam_id: int,
    question_id: int,
    body: QuestionIn,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.update_exam_question(db, exam_id, question_id, body)
    search_service.schedule_question_sync(background, exam_id)
    return ok(data)


@router.delete("/exams/{exam_id}/questions/{question_id}", summary="删除题目")
async def delete_exam_question(
    exam_id: int,
    question_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await service.delete_exam_question(db, exam_id, question_id)
    # 题目已删，sync_question 查不到记录会自动从索引摘掉
    search_service.schedule_question_sync(background, exam_id, question_id=question_id)
    return ok(None)


# ---------------- 考生名单（需登录） ----------------


@router.post("/exams/{exam_id}/import/participants", summary="导入考生名单（CSV / Excel）")
async def import_participants_file(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
    file: Annotated[UploadFile, File(description=".csv 或 .xlsx")],
    replace: Annotated[bool, Query(description="是否先清空已有名单")] = False,
) -> dict[str, Any]:
    data = await upload_service.read_limited(file, MAX_IMPORT_BYTES)
    return ok(
        await submission_service.import_participants_from_file(
            db, exam_id, filename=file.filename, data=data, replace=replace
        )
    )


@router.get("/exams/{exam_id}/participants", summary="考生名单")
async def list_participants(
    exam_id: int,
    params: PageDep,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    items, total = await submission_service.list_participants(db, exam_id, params)
    return page_response(items, total, params)


@router.delete("/exams/{exam_id}/participants/{participant_id}", summary="移除考生")
async def delete_participant(
    exam_id: int,
    participant_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await submission_service.delete_participant(db, exam_id, participant_id)
    return ok(None)


# ---------------- 成绩与评判（需登录） ----------------


@router.get("/exams/{exam_id}/submissions", summary="成绩列表")
async def list_submissions(
    exam_id: int,
    params: PageDep,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    items, total = await submission_service.list_submissions(db, exam_id, params)
    return page_response(items, total, params)


@router.get("/exams/{exam_id}/review", summary="待评判答卷列表")
async def list_pending_reviews(
    exam_id: int,
    params: PageDep,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    # 与「全部答卷」共用同一套组装逻辑，只是多一个过滤条件
    items, total = await submission_service.list_submissions(db, exam_id, params, pending_only=True)
    return page_response(items, total, params)


@router.post("/exams/{exam_id}/settle-expired", summary="批量结算已超时的答卷")
async def settle_expired_submissions(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    """把「已超时但仍显示进行中」的答卷结算掉。

    超时自动提交是惰性的，考生关掉页面后答卷会一直停在「进行中」——这个接口
    让管理端按需批量收尾，不必等考生下次进来。
    """
    return ok(await submission_service.settle_expired_submissions(db, exam_id))


@router.get("/submissions/{submission_id}", summary="答卷详情（含标准答案）")
async def get_submission_detail(
    submission_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await submission_service.get_submission_detail(db, submission_id))


@router.post(
    "/submissions/{submission_id}/reset-session", summary="重置答卷设备会话（允许换机续答）"
)
async def reset_submission_session(
    submission_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await submission_service.reset_submission_session(db, submission_id)
    return ok(None)


@router.post("/answers/{answer_id}/score", summary="人工评分")
async def score_answer(
    answer_id: int,
    body: ScoreAnswerRequest,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await submission_service.score_answer(db, answer_id, body))


# ---------------- 刷题（公开，凭 token） ----------------


@router.get("/take/{token}", summary="考生入口信息（公开）")
async def get_take_info(token: str, db: DbSession) -> dict[str, Any]:
    return ok(await service.get_take_info(db, token))


@router.get("/take/{token}/questions", summary="取题目（不含答案，公开）")
async def list_take_questions(token: str, db: DbSession) -> dict[str, Any]:
    return ok(await service.list_take_questions(db, token))


@router.post("/take/{token}/check", summary="刷题判题（返回答案与解析，公开）")
async def check_answer(token: str, body: JudgeRequest, db: DbSession) -> dict[str, Any]:
    return ok(await service.judge_question(db, token, body))


# ---------------- 错题本（刷题模式，按 learner_key 聚合，公开） ----------------
#
# 不挂在 /take/{token} 下：错题本跨考试聚合，复习也不要求考试仍开放——
# 学习者标识本身就是访问凭证（随机 UUID，无身份信息），泄露最多丢错题记录。


@router.get("/wrongbook", summary="错题本列表（待复习 / 稍后 / 已掌握，公开）")
async def wrongbook_list(
    learner_key: Annotated[str, Query(min_length=8, max_length=64)],
    db: DbSession,
) -> dict[str, Any]:
    return ok(await wrongbook_service.list_wrongbook(db, learner_key))


@router.post("/wrongbook/review", summary="错题复习作答（客观题服务端判卷，推进艾宾浩斯阶段）")
async def wrongbook_review(body: WrongBookReviewRequest, db: DbSession) -> dict[str, Any]:
    return ok(
        await wrongbook_service.review(
            db,
            learner_key=body.learner_key,
            question_id=body.question_id,
            user_answer=body.user_answer,
            passed=body.passed,
        )
    )


@router.get("/wrongbook/{question_id}/solution", summary="查看错题解析（只读，不推进复习阶段）")
async def wrongbook_solution(
    question_id: int,
    learner_key: Annotated[str, Query(min_length=8, max_length=64)],
    db: DbSession,
) -> dict[str, Any]:
    return ok(await wrongbook_service.reveal(db, learner_key, question_id))


@router.delete("/wrongbook/{question_id}", summary="从错题本移除")
async def wrongbook_remove(
    question_id: int,
    learner_key: Annotated[str, Query(min_length=8, max_length=64)],
    db: DbSession,
) -> dict[str, Any]:
    await wrongbook_service.remove(db, learner_key=learner_key, question_id=question_id)
    return ok(None)


# ---------------- 考试模式（公开，凭 token） ----------------


@router.post("/take/{token}/start", summary="开始考试（名单校验 + 知情同意）")
async def start_exam(
    token: str,
    body: StartExamRequest,
    request: Request,
    response: Response,
    db: DbSession,
) -> dict[str, Any]:
    data, cookie_name, raw_nonce = await submission_service.start_exam_session(
        db, token, body, cookies=request.cookies
    )
    if raw_nonce is not None:
        response.set_cookie(
            key=cookie_name,
            value=raw_nonce,
            max_age=7 * 24 * 3600,
            httponly=True,
            secure=settings.is_production,
            samesite="lax",
            path="/",
        )
    return ok(data)


@router.post("/take/{token}/save", summary="保存单题作答")
async def save_answer(token: str, body: SaveAnswerRequest, db: DbSession) -> dict[str, Any]:
    return ok(await submission_service.save_answer(db, token, body))


@router.post("/take/{token}/submit", summary="提交答卷并判分")
async def submit_exam(
    token: str,
    body: SubmitExamRequest,
    background: BackgroundTasks,
    db: DbSession,
) -> dict[str, Any]:
    data = await submission_service.submit_exam(db, token, body)
    # 交卷通知（可选，NOTIFY_EXAM_SUBMIT 控制）放在后台任务里，不拖慢考生提交。
    # 考试名此刻在会话内顺手取好，后台任务里就不用再开数据库会话。
    exam = await repo.get_exam_by_token(db, token)
    background.add_task(
        notify_service.exam_submitted_task,
        title=exam.title if exam else "",
        name=str(data["name"]),
        student_no=str(data["student_no"]),
        total_score=float(data["total_score"]),
        submitted_at=data["submitted_at"],
    )
    return ok(data)


@router.get("/take/{token}/result", summary="查询本人成绩与评语（公开）")
async def get_result(
    token: str,
    db: DbSession,
    student_no: Annotated[str, Query(min_length=1, description="学号")],
    name: Annotated[str, Query(min_length=1, description="姓名")],
) -> dict[str, Any]:
    return ok(await submission_service.get_result(db, token, student_no=student_no, name=name))


# ---------------- 监控与统计（P7a / P7b，见 proctor_router / stats_router） ----------------

router.include_router(proctor_router.router)
router.include_router(stats_router.router)
