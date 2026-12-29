import { BarChart, LineChart, RadarChart } from 'echarts/charts'
import { GridComponent, LegendComponent, TooltipComponent } from 'echarts/components'
import { init, use } from 'echarts/core'
import { CanvasRenderer } from 'echarts/renderers'

// 多个报表共用同一动态模块，首次渲染时只注册一次。
use([BarChart, LineChart, RadarChart, GridComponent, LegendComponent, TooltipComponent, CanvasRenderer])
export { init }
