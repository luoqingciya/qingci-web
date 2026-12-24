"""导出构建器（规划书 11.8）。

本模块是**纯函数**：输入是 :func:`app.modules.exam.stats_service.get_exam_statistics`
装配好的 payload，输出是可直接作为 HTTP 响应体的 bytes。不碰数据库、不读配置之外的状态，
因此每个格式都能用单测逐格/逐行比对。

四种格式与用途（规划书 11.8）：

| 格式 | 内容 | 用途 |
|---|---|---|
| Excel | 总成绩 / 题目分析 / 知识点分析 / 行为异常 四表 | 归档、上报 |
| CSV | 总成绩单 | 快速处理 |
| JSON | 完整原始数据 | 二次分析 |
| PDF | 单人成绩报告（含雷达图） | 发给考生 |

两个实现取舍：

- **CSV 带 UTF-8 BOM**。国内用户双击 CSV 默认用 Excel 打开，无 BOM 会整片乱码——
  这与导入侧兼容 GBK 是同一个现实问题的两面。
- **PDF 用 reportlab 的 CID 中文字体 `STSong-Light`**，不随包附带字体文件。
  内置的 Helvetica 系列不含汉字，直接画中文会变成黑块。
"""

from __future__ import annotations

import json
from typing import Any

from app.core import accel

XLSX_MIME = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
CSV_MIME = "text/csv; charset=utf-8"
JSON_MIME = "application/json; charset=utf-8"
PDF_MIME = "application/pdf"

# ---------------- 行构造（Excel 与 CSV 共用，保证两处口径一致） ----------------

#: Sheet1「总成绩」表头
SCORE_HEADERS = [
    "学号",
    "姓名",
    "总分",
    "满分",
    "排名",
    "百分位",
    "切屏次数",
    "抓拍次数",
    "提交时间",
]

#: Sheet2「题目分析」表头
QUESTION_HEADERS = ["题号", "题型", "满分", "平均分", "正确率", "区分度", "作答人数"]

#: Sheet3「知识点分析」表头
KNOWLEDGE_HEADERS = ["知识点", "题目数", "参考人数", "满分合计", "得分合计", "掌握度"]

#: Sheet4「行为异常」表头
#: 前 7 列与规划书 11.8 一致；后 3 列是补充（失焦、异常合计、设备指纹），
#: 因为「行为异常」表若只有切屏次数，看不出指纹维度的问题。
BEHAVIOR_HEADERS = [
    "学号",
    "姓名",
    "切屏次数",
    "抓拍图片链接",
    "IP",
    "浏览器",
    "操作系统",
    "失焦次数",
    "异常合计",
    "设备指纹",
]


def _number(value: Any) -> str:
    return "—" if value is None else str(value)


def _neutralize(value: Any) -> Any:
    """中和电子表格公式注入（CSV / Excel DDE Injection，由 Rust `qingci_accel` 实现）。

    纯数字（如区分度 ``-0.25``）保持原样：加引号会失去数值形态，
    影响排序与二次计算。
    """
    if not isinstance(value, str) or not value:
        return value
    if value[0] in "+-":
        try:
            float(value)
        except ValueError:
            pass
        else:
            return value
    return accel.neutralize_formula(value)


# ---------------- Excel / CSV / JSON（Excel 与 CSV 由 Rust `qingci_accel` 生成） ----------------


def build_workbook(payload: dict[str, Any], *, site_url: str = "") -> bytes:
    """生成四 Sheet 的 Excel（规划书 11.8）。"""
    payload_json = json.dumps(payload, ensure_ascii=False, default=str)
    return accel.export_exam_xlsx(payload_json, site_url)


def build_scores_csv(payload: dict[str, Any]) -> bytes:
    """总成绩单 CSV（带 BOM，Excel 直接打开不乱码）。"""
    payload_json = json.dumps(payload, ensure_ascii=False, default=str)
    return accel.export_exam_csv(payload_json)


def build_json(payload: dict[str, Any]) -> bytes:
    """完整原始数据 JSON，供二次分析。

    ``ensure_ascii=False`` 让中文原样输出；缩进 2 便于人工查看与 diff。
    """
    return json.dumps(payload, ensure_ascii=False, indent=2, default=str).encode("utf-8")


def build_report_pdf(report: dict[str, Any], *, site_url: str = "") -> bytes:
    from app.modules.exam.report_pdf import build_report_pdf as render

    return render(report, site_url=site_url)
