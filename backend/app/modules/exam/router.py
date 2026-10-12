"""考试模块路由（规划书第十一章）。

P0 仅占位；实现在 P6「考试」与 P7「监控与分析」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/exam", tags=["exam"])

# 后台（需登录）
#   GET    /api/exam/exams                     考试列表（含归档、回收站分组）
#   POST   /api/exam/exams                     创建考试
#   GET    /api/exam/exams/{id}                考试详情
#   PUT    /api/exam/exams/{id}                编辑考试
#   POST   /api/exam/exams/{id}/archive        归档
#   POST   /api/exam/exams/{id}/restore        从回收站还原
#   DELETE /api/exam/exams/{id}                软删除
#   DELETE /api/exam/exams/{id}/purge          彻底删除（需标题确认）
#   POST   /api/exam/exams/{id}/import/questions   导入题目
#   POST   /api/exam/exams/{id}/import/participants 导入考生名单
#   GET    /api/exam/exams/{id}/monitor        实时监控数据（轮询）
#   GET    /api/exam/exams/{id}/stats          统计分析
#   GET    /api/exam/exams/{id}/export         导出（Excel / CSV / PDF / JSON）
#   GET    /api/exam/exams/{id}/review         待评判列表
#   POST   /api/exam/answers/{id}/score        人工评分
#
# 考生端（凭 token 公开访问）
#   GET    /api/exam/take/{token}              校验 token 与考试状态
#   POST   /api/exam/take/{token}/consent      知情同意 + 名单校验，开始答题
#   GET    /api/exam/take/{token}/questions    获取题目
#   POST   /api/exam/take/{token}/answers      保存单题作答
#   POST   /api/exam/take/{token}/submit       交卷
#   POST   /api/exam/take/{token}/proctor       切屏 / 心跳 / 抓拍上报
#   GET    /api/exam/take/{token}/result       查询本人成绩
#   GET    /api/exam/snapshot/{id}             抓拍图片（需鉴权）
