import { describe, expect, it } from "vitest";
import {
  DEFAULT_PAGE_GRID_METRICS,
  clampPageIndex,
  computePageGridLayout,
  getPageCount,
  getPageGridMetricsForIconSize,
  paginateItems,
  reconcilePageAfterResize,
  resolveCrossPageDropIndex,
  resolvePageEntryGlobalIndex,
  resolveWheelPageStep,
  sliceItemsForPage,
} from "../pagination";

describe("分页网格纯逻辑（pagination.ts）", () => {
  it("按固定图标尺寸与间距准确计算 1080p 与高 DPI 缩放下的行列容量", () => {
    // 1920x1080 100% DPI 可用区域约 1280x850 -> 8x5 = 40
    expect(computePageGridLayout(1280, 850)).toEqual({
      cols: 8,
      rows: 5,
      pageSize: 40,
    });
    // 150% DPI 下逻辑可用区域约 1152x502 -> 7x3 = 21
    expect(computePageGridLayout(1152, 502)).toEqual({
      cols: 7,
      rows: 3,
      pageSize: 21,
    });
    // 极小容器受 minCols / minRows 下限保护
    expect(computePageGridLayout(100, 80, DEFAULT_PAGE_GRID_METRICS)).toEqual({
      cols: 2,
      rows: 1,
      pageSize: 2,
    });
  });

  it("总数刚好整页时不多出空白尾页", () => {
    const items = Array.from({ length: 80 }, (_, i) => `app-${i}`);
    expect(getPageCount(items.length, 40)).toBe(2);

    const pages = paginateItems(items, 40);
    expect(pages).toHaveLength(2);
    expect(pages[0]).toHaveLength(40);
    expect(pages[1]).toHaveLength(40);
    expect(pages[1][39]).toBe("app-79");
  });

  it("最后一页不满时正确切分尾页且不补齐空项", () => {
    const items = Array.from({ length: 125 }, (_, i) => `app-${i}`);
    expect(getPageCount(items.length, 40)).toBe(4);

    const pages = paginateItems(items, 40);
    expect(pages.map((p) => p.length)).toEqual([40, 40, 40, 5]);
    expect(sliceItemsForPage(items, 3, 40)).toEqual([
      "app-120",
      "app-121",
      "app-122",
      "app-123",
      "app-124",
    ]);
  });

  it("删到或合并到空尾页时当前页码自动回退到有效尾页", () => {
    // 原本 41 个条目每页 40 个，在第 2 页（index=1）仅 1 项；合并后变成 40 项仅剩 1 页
    expect(clampPageIndex(1, 40, 40)).toBe(0);
    // 原本 81 项在第 3 页（index=2），合并后 80 项回退到 index=1
    expect(clampPageIndex(2, 80, 40)).toBe(1);
    // 空列表仍稳定停在 0 页
    expect(clampPageIndex(3, 0, 40)).toBe(0);
    expect(clampPageIndex(-2, 125, 40)).toBe(0);
  });

  it("窗口缩放导致每页容量变化时尽量停留在原首批图标所在页", () => {
    // 原每页 40 项、在第 2 页（anchor=40），缩放至 150% 后每页 21 项 -> floor(40/21)=1
    expect(reconcilePageAfterResize(1, 40, 21, 125)).toBe(1);
    // 原每页 21 项、在第 5 页（anchor=105），切回 100% 每页 40 项 -> floor(105/40)=2
    expect(reconcilePageAfterResize(5, 21, 40, 125)).toBe(2);
    // 目标页不越界
    expect(reconcilePageAfterResize(9, 10, 40, 50)).toBe(1);
  });

  it("跨页拖拽落点索引换算：支持满页、不满尾页与边界钳制", () => {
    // 每页 40 项共 125 项（4 页）
    // 拖到第 2 页（index=1）第 3 格（local=2） -> 全局 42
    expect(resolveCrossPageDropIndex(1, 2, 40, 125)).toBe(42);
    // 拖到不满尾页（index=3，仅 5 项）第 10 格 -> 钳制到末尾全局 124
    expect(resolveCrossPageDropIndex(3, 10, 40, 125)).toBe(124);
    // 拖到第 1 页第 0 格 -> 全局 0
    expect(resolveCrossPageDropIndex(0, 0, 40, 125)).toBe(0);
    // 负局部索引保护
    expect(resolveCrossPageDropIndex(2, -3, 40, 125)).toBe(80);
  });

  it("拖拽跨页翻页时的占位入口全局索引按翻页方向自然衔接", () => {
    // 每页 40 项共 125 项
    // 向右翻到第 2 页（index=1）落在页首 40
    expect(resolvePageEntryGlobalIndex(1, "next", 40, 125)).toBe(40);
    // 向左翻回第 1 页（index=0）落在页尾 39
    expect(resolvePageEntryGlobalIndex(0, "prev", 40, 125)).toBe(39);
    // 向右翻到不满尾页（index=3）落在页首 120
    expect(resolvePageEntryGlobalIndex(3, "next", 40, 125)).toBe(120);
  });

  it("滚轮与触控板横向滑动翻页方向判定正确且忽略微小抖动", () => {
    expect(resolveWheelPageStep(0, 120)).toBe(1);
    expect(resolveWheelPageStep(0, -120)).toBe(-1);
    expect(resolveWheelPageStep(45, 5)).toBe(1);
    expect(resolveWheelPageStep(-45, 5)).toBe(-1);
    expect(resolveWheelPageStep(3, -4)).toBe(0);
  });

  it("四档图标大小（64/80/96/112）切换后产出对应递减的每页容量与缩放后的图标尺寸", () => {
    const cap64 = computePageGridLayout(1536, 910, getPageGridMetricsForIconSize(64));
    const cap80 = computePageGridLayout(1536, 910, getPageGridMetricsForIconSize(80));
    const cap96 = computePageGridLayout(1536, 910, getPageGridMetricsForIconSize(96));
    const cap112 = computePageGridLayout(1536, 910, getPageGridMetricsForIconSize(112));

    expect(cap64.pageSize).toBeGreaterThan(cap80.pageSize);
    expect(cap80.pageSize).toBeGreaterThan(cap96.pageSize);
    expect(cap96.pageSize).toBeGreaterThan(cap112.pageSize);
    expect(getPageGridMetricsForIconSize(96)).toEqual(DEFAULT_PAGE_GRID_METRICS);
    expect(getPageGridMetricsForIconSize(999)).toEqual(DEFAULT_PAGE_GRID_METRICS);
  });
});
