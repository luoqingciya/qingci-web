"""博客模块路由（规划书第八章）。

路径划分：

- **公开**（``/api/blog/*``）：列表、详情、分类、标签、归档；
- **后台**（``/api/blog/admin/*``）：全部需登录。

为什么后台统一加 ``/admin`` 前缀：公开详情按 ``slug`` 取（``/posts/{slug}``），
后台按 ``id`` 取，若都写成 ``/posts/{x}`` 会产生路由歧义，无法区分。

统一响应格式：成功 ``ok(data)``，失败抛 ``BizError``，本文件不出现 try/except。
"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, BackgroundTasks, Query

from app.core.config import settings
from app.core.pagination import PageDep, page_response
from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.blog import service
from app.modules.blog.models import PostStatus
from app.modules.blog.schemas import (
    CategoryCreate,
    CategoryUpdate,
    PostCreate,
    PostFromShareRequest,
    PostStatusUpdate,
    PostUpdate,
    TagCreate,
    TagMerge,
    TagUpdate,
)
from app.modules.search import service as search_service

router = APIRouter(prefix="/blog", tags=["blog"])


# ---------------- 公开读取 ----------------


if not settings.QINGCI_RUST_ROUTES:

    @router.get("/posts", summary="文章列表（仅已发布且已到发布时间）")
    async def list_posts(
        params: PageDep,
        db: DbSession,
        category: Annotated[str | None, Query(description="分类 slug")] = None,
        tag: Annotated[str | None, Query(description="标签 slug")] = None,
    ) -> dict[str, Any]:
        items, total = await service.list_posts(
            db,
            params,
            category_slug=category,
            tag_slug=tag,
            statuses=[PostStatus.PUBLISHED],
            # 定时发布的文章到点才出现，这一条是「到点自动可见」的实现
            visible_only=True,
        )
        return page_response(items, total, params)

    @router.get("/posts/{slug}", summary="文章详情（草稿对外不可见）")
    async def get_post(slug: str, db: DbSession) -> dict[str, Any]:
        return ok(await service.get_post_detail(db, slug))

    @router.get("/categories", summary="分类列表")
    async def list_categories(db: DbSession) -> dict[str, Any]:
        return ok(await service.list_categories(db))

    @router.get("/tags", summary="标签列表")
    async def list_tags(db: DbSession) -> dict[str, Any]:
        return ok(await service.list_tags(db))

    @router.get("/archive", summary="归档（按年份统计）")
    async def list_archive(db: DbSession) -> dict[str, Any]:
        return ok(await service.list_archive(db))

    # ⚠️ 必须注册在 `/archive/{year}` **之前**：FastAPI 按注册顺序匹配，反过来的话
    # `/archive/all` 会先被 `/archive/{year}` 捕获，`"all"` 解析成 int 失败 → 422。
    @router.get("/archive/all", summary="归档（按年份分组，一次给出全部文章）")
    async def list_archive_grouped(db: DbSession) -> dict[str, Any]:
        return ok(await service.list_archive_grouped(db))

    @router.get("/archive/{year}", summary="某年份的文章")
    async def list_archive_year(year: int, db: DbSession) -> dict[str, Any]:
        return ok(await service.list_posts_in_year(db, year))


# ---------------- 后台（需登录） ----------------


@router.get("/admin/posts", summary="文章列表（含草稿）")
async def admin_list_posts(
    params: PageDep,
    user: CurrentUser,
    db: DbSession,
    status: Annotated[int | None, Query(ge=0, le=1, description="0 草稿 1 发布")] = None,
) -> dict[str, Any]:
    statuses = [PostStatus(status)] if status is not None else None
    items, total = await service.list_posts(
        db, params, statuses=statuses, default_sort="updated_at"
    )
    return page_response(items, total, params)


@router.post("/admin/posts", status_code=201, summary="新建文章（草稿）")
async def admin_create_post(
    body: PostCreate,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.create_post(db, body)
    # 草稿不进索引（search_service 内部会判断状态），但先建草稿再发布时
    # 发布那一步会推送，这里保持一致地挂一次任务
    search_service.schedule_post_sync(background, data["id"])
    return ok(data)


@router.get("/admin/posts/{post_id}", summary="文章详情（按 id，含草稿）")
async def admin_get_post(
    post_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.get_post_for_admin(db, post_id))


@router.patch("/admin/posts/{post_id}", summary="更新文章（支持部分字段，供自动保存）")
async def admin_update_post(
    post_id: int,
    body: PostUpdate,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.update_post(db, post_id, body)
    search_service.schedule_post_sync(background, post_id)
    return ok(data)


@router.post("/admin/posts/from-share", status_code=201, summary="把分享转为博客草稿")
async def admin_create_post_from_share(
    body: PostFromShareRequest,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.create_post_from_share(db, body)
    search_service.schedule_post_sync(background, data["id"])
    return ok(data)


@router.post("/admin/posts/{post_id}/publish", summary="发布 / 转草稿（可指定发布时间）")
async def admin_set_status(
    post_id: int,
    body: PostStatusUpdate,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    data = await service.set_post_status(
        db,
        post_id,
        body.status,
        auto_share=body.auto_share,
        # 传了未来时间就是定时发布：到点自动对外可见
        published_at=body.published_at,
    )
    # 发布 → 写入索引；转回草稿 → 从索引移除（sync_post 按状态自动分流）
    search_service.schedule_post_sync(background, post_id)
    return ok(data)


@router.delete("/admin/posts/{post_id}", summary="删除文章")
async def admin_delete_post(
    post_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await service.delete_post(db, post_id)
    # 文章已删除，sync_post 查不到记录，会自动从索引里摘掉
    search_service.schedule_post_sync(background, post_id)
    return ok(None)


@router.post("/admin/categories", status_code=201, summary="新建分类")
async def admin_create_category(
    body: CategoryCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.create_category(db, body))


@router.post("/admin/tags", status_code=201, summary="新建标签")
async def admin_create_tag(
    body: TagCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.create_tag(db, body))


# ---------------- 分类 / 标签的治理（改名、删除、合并） ----------------
#
# 这一组端点的存在理由：此前分类与标签**只增不减**（只有列表和新建），任何建错的
# 东西都只能去改数据库——而「重名」正是这个缺口最容易撞到的表现（唯一约束只在
# slug 上，同名可以反复创建成功，且 slug 会被自动加后缀或随机兜底，不报错）。


@router.get("/admin/categories", summary="分类列表（含文章数）")
async def admin_list_categories(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.list_categories_with_counts(db))


@router.patch("/admin/categories/{category_id}", summary="分类改名 / 改 slug")
async def admin_update_category(
    category_id: int,
    body: CategoryUpdate,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    updated = await service.update_category(db, category_id, body)
    if body.name is not None:
        post_ids = await service.list_published_post_ids_for_category(db, category_id)
        search_service.schedule_posts_sync(background, post_ids)
    return ok(updated)


@router.delete("/admin/categories/{category_id}", summary="删除分类")
async def admin_delete_category(
    category_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
    force: Annotated[bool, Query(description="该分类下有文章时是否仍然删除")] = False,
) -> dict[str, Any]:
    post_ids = await service.list_published_post_ids_for_category(db, category_id)
    await service.delete_category(db, category_id, force=force)
    search_service.schedule_posts_sync(background, post_ids)
    return ok(None)


@router.get("/admin/tags", summary="标签列表（含文章数）")
async def admin_list_tags(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.list_tags_with_counts(db))


@router.patch("/admin/tags/{tag_id}", summary="标签改名 / 改 slug")
async def admin_update_tag(
    tag_id: int,
    body: TagUpdate,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    updated = await service.update_tag(db, tag_id, body)
    if body.name is not None:
        post_ids = await service.list_published_post_ids_for_tag(db, tag_id)
        search_service.schedule_posts_sync(background, post_ids)
    return ok(updated)


@router.delete("/admin/tags/{tag_id}", summary="删除标签")
async def admin_delete_tag(
    tag_id: int,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
    force: Annotated[bool, Query(description="该标签仍被文章使用时是否仍然删除")] = False,
) -> dict[str, Any]:
    post_ids = await service.list_published_post_ids_for_tag(db, tag_id)
    await service.delete_tag(db, tag_id, force=force)
    search_service.schedule_posts_sync(background, post_ids)
    return ok(None)


@router.post("/admin/tags/{tag_id}/merge", summary="合并标签（本标签并入目标标签）")
async def admin_merge_tag(
    tag_id: int,
    body: TagMerge,
    background: BackgroundTasks,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    post_ids = await service.list_published_post_ids_for_tag(db, tag_id)
    merged = await service.merge_tag(db, tag_id, body.target_id)
    search_service.schedule_posts_sync(background, post_ids)
    return ok(merged)


if not settings.QINGCI_RUST_ROUTES:

    @router.get("/admin/posts/{post_id}/revisions", summary="最近 30 个文章版本")
    async def admin_revisions(post_id: int, user: CurrentUser, db: DbSession) -> dict[str, Any]:
        return ok(await service.list_revisions(db, post_id))

    @router.get("/admin/posts/{post_id}/revisions/{revision_id}", summary="读取文章历史版本")
    async def admin_revision(
        post_id: int, revision_id: int, user: CurrentUser, db: DbSession
    ) -> dict[str, Any]:
        return ok(await service.get_revision(db, post_id, revision_id))
