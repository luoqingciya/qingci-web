"""工作台模块路由（规划书第十章）。

P0 仅占位；实现在 P5「工作台」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/ws", tags=["workspace"])

# P5 计划端点：
#   GET    /api/ws/dashboard            仪表盘聚合数据
#   GET    /api/ws/todos                待办列表
#   POST   /api/ws/todos                新建待办
#   PUT    /api/ws/todos/{id}           更新待办
#   PATCH  /api/ws/todos/{id}/status    状态流转
#   DELETE /api/ws/todos/{id}           删除待办
#   GET    /api/ws/notes                笔记列表
#   POST   /api/ws/notes                新建笔记
#   PUT    /api/ws/notes/{id}           更新笔记
#   DELETE /api/ws/notes/{id}           删除笔记
#   POST   /api/ws/ai/parse-todo        AI 解析自然语言待办
#   POST   /api/ws/ai/summarize         AI 摘要 / 改写
