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
import math
from io import BytesIO
from typing import Any

from reportlab.graphics.charts.barcharts import HorizontalBarChart
from reportlab.graphics.shapes import Drawing
from reportlab.lib import colors
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle, getSampleStyleSheet
from reportlab.lib.units import mm
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from reportlab.platypus import (
    Flowable,
    Paragraph,
    SimpleDocTemplate,
    Spacer,
    Table,
    TableStyle,
)

from app.core import accel

XLSX_MIME = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
CSV_MIME = "text/csv; charset=utf-8"
JSON_MIME = "application/json; charset=utf-8"
PDF_MIME = "application/pdf"

#: 中文字体（reportlab 内置的 Adobe CID 字体，无需附带字体文件）
CJK_FONT = "STSong-Light"


def _register_cjk_font() -> None:
    """注册中文字体。重复注册同一字体是幂等的，reportlab 会直接返回。"""
    if CJK_FONT not in pdfmetrics.getRegisteredFontNames():
        pdfmetrics.registerFont(UnicodeCIDFont(CJK_FONT))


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


def _percent(value: Any) -> str:
    """百分比统一两位小数。

    后端算出来的是 ``Decimal(…, 2)``，转成 float 后 ``100.00`` 会显示成 ``100.0``，
    同一张表里就会出现 ``100.0%`` 与 ``50.00%`` 两种精度。统一格式化后再输出。
    """
    return "—" if value is None else f"{float(value):.2f}%"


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


# ---------------- PDF ----------------


class _RadarChart(Flowable):
    """知识点雷达图。

    reportlab 的标准图表库没有雷达图，因此用 canvas 图元手绘：
    若干条从圆心出发的轴 + 若干圈参考环 + 一条数据多边形。
    """

    def __init__(self, labels: list[str], values: list[float], size: float = 78 * mm) -> None:
        super().__init__()
        self.labels = labels
        self.values = values
        self.size = size
        self.width = size
        self.height = size

    def wrap(self, availWidth: float, availHeight: float) -> tuple[float, float]:
        return (self.width, self.height)

    def draw(self) -> None:
        canvas = self.canv
        count = len(self.labels)
        if count < 3:  # pragma: no cover - 调用方已保证 ≥3
            return

        center = self.size / 2
        radius = self.size * 0.34
        canvas.saveState()
        canvas.setFont(CJK_FONT, 8)

        # 参考环（25/50/75/100）
        for step in (0.25, 0.5, 0.75, 1.0):
            canvas.setStrokeColor(colors.HexColor("#CCCCCC"))
            canvas.setLineWidth(0.4)
            points = [self._point(center, radius * step, index, count) for index in range(count)]
            path = canvas.beginPath()
            path.moveTo(*points[0])
            for point in points[1:]:
                path.lineTo(*point)
            path.close()
            canvas.drawPath(path)

        # 轴与标签
        for index, label in enumerate(self.labels):
            end = self._point(center, radius, index, count)
            canvas.setStrokeColor(colors.HexColor("#BBBBBB"))
            canvas.line(center, center, end[0], end[1])
            label_at = self._point(center, radius * 1.18, index, count)
            canvas.setFillColor(colors.HexColor("#333333"))
            canvas.drawCentredString(label_at[0], label_at[1] - 3, label)

        # 数据多边形
        data_points = [
            self._point(center, radius * max(0.0, min(100.0, value)) / 100.0, index, count)
            for index, value in enumerate(self.values)
        ]
        canvas.setFillColor(colors.HexColor("#7AA2F7"))
        canvas.setFillAlpha(0.35)
        canvas.setStrokeColor(colors.HexColor("#3D6FD6"))
        canvas.setLineWidth(1.2)
        path = canvas.beginPath()
        path.moveTo(*data_points[0])
        for point in data_points[1:]:
            path.lineTo(*point)
        path.close()
        canvas.drawPath(path, stroke=1, fill=1)

        canvas.setFillAlpha(1)
        canvas.setFillColor(colors.HexColor("#3D6FD6"))
        for point in data_points:
            canvas.circle(point[0], point[1], 1.4, stroke=0, fill=1)

        canvas.restoreState()

    @staticmethod
    def _point(center: float, radius: float, index: int, count: int) -> tuple[float, float]:
        # 从正上方开始顺时针分布，第一个知识点落在 12 点方向
        angle = -math.pi / 2 + 2 * math.pi * index / count
        return center + radius * math.cos(angle), center + radius * math.sin(angle)


def _duration(seconds: int | None) -> str:
    if not seconds or seconds <= 0:
        return "—"
    minutes, rest = divmod(int(seconds), 60)
    return f"{minutes}分{rest}秒" if minutes else f"{rest}秒"


def _bar_chart(
    categories: list[str],
    values: list[float],
    *,
    highlight: int | None = None,
    max_value: float | None = None,
) -> Drawing:
    """横向条形图（班级得分段分布与逐题得分率共用）。

    ``highlight`` 高亮第几个类目（本人所在分段）；``max_value`` 固定值轴
    上限（得分率固定 100），不传则自动缩放。
    """
    height = max(50 * mm, 9 * mm * len(categories) + 22 * mm)
    drawing = Drawing(160 * mm, height)
    chart = HorizontalBarChart()
    # 左侧留出类目标签宽度，下方留出值轴刻度
    chart.x, chart.y = 26 * mm, 10 * mm
    chart.width, chart.height = 126 * mm, height - 18 * mm
    chart.data = [values]
    chart.categoryAxis.categoryNames = categories
    chart.categoryAxis.labels.fontName = CJK_FONT
    chart.categoryAxis.labels.fontSize = 8
    chart.valueAxis.valueMin = 0
    if max_value is not None:
        chart.valueAxis.valueMax = max_value
    chart.valueAxis.labels.fontName = CJK_FONT
    chart.valueAxis.labels.fontSize = 7
    chart.valueAxis.strokeColor = colors.HexColor("#CCCCCC")
    chart.categoryAxis.strokeColor = colors.HexColor("#BBBBBB")
    chart.bars[0].fillColor = colors.HexColor("#7AA2F7")
    chart.bars[0].strokeColor = None
    if highlight is not None:
        chart.bars[(0, highlight)].fillColor = colors.HexColor("#3D6FD6")
    drawing.add(chart)
    return drawing


def build_report_pdf(report: dict[str, Any], *, site_url: str = "") -> bytes:
    """单人成绩报告 PDF（规划书 11.8）。"""
    _register_cjk_font()

    buffer = BytesIO()
    document = SimpleDocTemplate(
        buffer,
        pagesize=A4,
        leftMargin=18 * mm,
        rightMargin=18 * mm,
        topMargin=16 * mm,
        bottomMargin=16 * mm,
        title=f"{report.get('name', '')} 成绩报告",
    )

    base = getSampleStyleSheet()
    title_style = ParagraphStyle(
        "CJKTitle", parent=base["Title"], fontName=CJK_FONT, fontSize=18, leading=24
    )
    heading_style = ParagraphStyle(
        "CJKHeading", parent=base["Heading2"], fontName=CJK_FONT, fontSize=12, leading=18
    )
    body_style = ParagraphStyle(
        "CJKBody", parent=base["BodyText"], fontName=CJK_FONT, fontSize=9, leading=14
    )
    cell_style = ParagraphStyle("CJKCell", parent=body_style, fontSize=8, leading=11)

    story: list[Any] = []
    exam = report.get("exam", {})
    story.append(Paragraph(_escape(exam.get("title")) or "成绩报告", title_style))
    story.append(Paragraph("成绩报告", heading_style))
    story.append(Spacer(1, 4 * mm))

    story.append(
        _facts_table(
            [
                ["姓名", report.get("name") or "", "学号", report.get("student_no") or ""],
                [
                    "总分",
                    f"{report.get('total_score', 0)} / {report.get('max_score', 0)}",
                    "名次",
                    f"{report.get('rank', 1)} / {report.get('total_students', 1)}",
                ],
                [
                    "百分位",
                    _percent(report.get("percentile")),
                    "答题耗时",
                    _duration(report.get("time_spent_sec")),
                ],
                ["提交时间", str(report.get("submitted_at") or "—"), "", ""],
            ],
            cell_style,
        )
    )
    story.append(Spacer(1, 6 * mm))

    knowledge = report.get("knowledge") or []
    story.append(Paragraph("知识点掌握度", heading_style))
    if len(knowledge) >= 3:
        story.append(
            _RadarChart(
                [str(item["tag"]) for item in knowledge],
                [float(item.get("mastery") or 0) for item in knowledge],
            )
        )
    elif knowledge:
        story.append(
            _facts_table(
                [[str(item["tag"]), _percent(item.get("mastery"))] for item in knowledge],
                cell_style,
            )
        )
    else:
        story.append(Paragraph("题目未标注知识点。", body_style))
    story.append(Spacer(1, 6 * mm))

    # 图表版：班级得分段分布（本人分段高亮）与逐题得分率
    distribution = report.get("distribution") or []
    if distribution:
        mine_index = next(
            (index for index, item in enumerate(distribution) if item.get("mine")), None
        )
        mine_label = distribution[mine_index]["segment"] if mine_index is not None else None
        story.append(Paragraph("班级得分段分布", heading_style))
        story.append(
            _bar_chart(
                [str(item["segment"]) for item in distribution],
                [float(item["count"]) for item in distribution],
                highlight=mine_index,
            )
        )
        if mine_label:
            story.append(Paragraph(f"你的得分率位于「{_escape(mine_label)}」档。", body_style))
        story.append(Spacer(1, 6 * mm))

    objective = [
        item for item in (report.get("answers") or []) if float(item.get("score") or 0) > 0
    ]
    if objective:
        story.append(Paragraph("逐题得分率", heading_style))
        # 单张 Drawing 不可分页，A4 可用帧高最多容纳 ~25 道题；超过 20 题按批次拆分多张图
        chart_batch = 20
        for start in range(0, len(objective), chart_batch):
            chunk = objective[start : start + chart_batch]
            story.append(
                _bar_chart(
                    [f"第{item['order_no']}题" for item in chunk],
                    [
                        min(
                            100.0,
                            float(item.get("earned", 0)) / float(item["score"]) * 100,
                        )
                        for item in chunk
                    ],
                    max_value=100.0,
                )
            )
            story.append(Spacer(1, 4 * mm))
        story.append(Spacer(1, 2 * mm))

    proctor = report.get("proctor") or {}
    story.append(Paragraph("监考数据", heading_style))
    story.append(
        Paragraph(
            "切屏 {tab} 次 · 失焦 {blur} 次 · 异常合计 {anomaly} 次 · 抓拍 {shots} 张".format(
                tab=proctor.get("tab_hidden_count", 0),
                blur=proctor.get("window_blur_count", 0),
                anomaly=proctor.get("anomaly_count", 0),
                shots=proctor.get("snapshot_count", 0),
            ),
            body_style,
        )
    )
    latest = proctor.get("latest_snapshot")
    if latest:
        base_url = site_url.rstrip("/")
        story.append(
            Paragraph(
                f"最近抓拍：{base_url}/api/exam/proctor/snapshots/{latest['id']}/file"
                "（需管理员登录后查看）",
                body_style,
            )
        )
    story.append(Spacer(1, 6 * mm))

    story.append(Paragraph("逐题明细", heading_style))
    story.append(_answers_table(report.get("answers") or [], cell_style))

    if (report.get("proctor") or {}).get("snapshot_count"):
        story.append(Spacer(1, 4 * mm))
    story.append(
        Paragraph(
            "说明：抓拍图片涉及考生屏幕内容，只能由管理员登录后在系统内查看，不提供匿名直链。",
            body_style,
        )
    )

    document.build(story)
    return buffer.getvalue()


def _facts_table(rows: list[list[Any]], cell_style: ParagraphStyle) -> Table:
    # ReportLab 的 Paragraph 按 XML 解析文本：姓名 / 学号 / 知识点里出现
    # ``&`` 或 ``<``（如 ``C++ & STL``）会直接抛异常让整份报告 500，必须逐个转义。
    table = Table(
        [[Paragraph(_escape(cell), cell_style) for cell in row] for row in rows],
        colWidths=[22 * mm, 52 * mm, 22 * mm, 52 * mm],
    )
    table.setStyle(
        TableStyle(
            [
                ("GRID", (0, 0), (-1, -1), 0.4, colors.HexColor("#DDDDDD")),
                ("BACKGROUND", (0, 0), (0, -1), colors.HexColor("#F4F6FA")),
                ("BACKGROUND", (2, 0), (2, -1), colors.HexColor("#F4F6FA")),
                ("VALIGN", (0, 0), (-1, -1), "MIDDLE"),
                ("LEFTPADDING", (0, 0), (-1, -1), 4),
                ("RIGHTPADDING", (0, 0), (-1, -1), 4),
                ("TOPPADDING", (0, 0), (-1, -1), 3),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 3),
            ]
        )
    )
    return table


def _answers_table(answers: list[dict[str, Any]], cell_style: ParagraphStyle) -> Table:
    headers = ["题号", "题型", "得分", "耗时", "考生作答", "参考答案", "评语"]
    rows: list[list[Any]] = [[Paragraph(f"<b>{item}</b>", cell_style) for item in headers]]
    for item in answers:
        rows.append(
            [
                Paragraph(_escape(item.get("order_no", "")), cell_style),
                Paragraph(_escape(item.get("type_label")), cell_style),
                Paragraph(f"{item.get('earned', 0)} / {item.get('score', 0)}", cell_style),
                Paragraph(_duration(item.get("time_spent_sec")), cell_style),
                Paragraph(_escape(item.get("user_answer")) or "（未作答）", cell_style),
                Paragraph(_escape(item.get("reference_answer")) or "（无）", cell_style),
                Paragraph(
                    (
                        "待评判"
                        if item.get("needs_manual_review")
                        else _escape(item.get("reviewer_comment")) or "—"
                    ),
                    cell_style,
                ),
            ]
        )

    table = Table(
        rows,
        colWidths=[10 * mm, 14 * mm, 18 * mm, 16 * mm, 42 * mm, 42 * mm, 32 * mm],
        repeatRows=1,
    )
    table.setStyle(
        TableStyle(
            [
                ("GRID", (0, 0), (-1, -1), 0.4, colors.HexColor("#DDDDDD")),
                ("BACKGROUND", (0, 0), (-1, 0), colors.HexColor("#E8EEF9")),
                ("VALIGN", (0, 0), (-1, -1), "TOP"),
                ("LEFTPADDING", (0, 0), (-1, -1), 3),
                ("RIGHTPADDING", (0, 0), (-1, -1), 3),
                ("TOPPADDING", (0, 0), (-1, -1), 3),
                ("BOTTOMPADDING", (0, 0), (-1, -1), 3),
            ]
        )
    )
    return table


def _escape(value: Any) -> str:
    """转义 Paragraph 的 XML 标记字符，避免考生作答里的 ``<`` 破坏排版。"""
    if value is None:
        return ""
    return str(value).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
