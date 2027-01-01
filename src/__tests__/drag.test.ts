import { describe, expect, it } from "vitest";
import {
  type TileSlotRect,
  computeAutoScrollDelta,
  hasExceededDragThreshold,
  reorderList,
  resolveDropInsertIndex,
  resolveDropIntent,
} from "../drag";

const mockSlots: TileSlotRect[] = [
  { id: "a", index: 0, left: 0, top: 0, width: 100, height: 100 },
  { id: "b", index: 1, left: 120, top: 0, width: 100, height: 100 },
  { id: "c", index: 2, left: 240, top: 0, width: 100, height: 100 },
  { id: "d", index: 3, left: 0, top: 120, width: 100, height: 100 },
];

describe("Pointer Events 拖拽排序纯逻辑与 2b 落点扩展点", () => {
  it("严格区分 5px 阈值：小于等于 5px 不进入拖拽，大于 5px 进入拖拽", () => {
    expect(hasExceededDragThreshold({ x: 10, y: 10 }, { x: 13, y: 14 })).toBe(
      false,
    ); // 距离恰好 5px
    expect(hasExceededDragThreshold({ x: 10, y: 10 }, { x: 16, y: 10 })).toBe(
      true,
    ); // 距离 6px
  });

  it("不可变重排列表顺序", () => {
    expect(reorderList(["a", "b", "c", "d"], 0, 2)).toEqual([
      "b",
      "c",
      "a",
      "d",
    ]);
    expect(reorderList(["a", "b", "c", "d"], 3, 1)).toEqual([
      "a",
      "d",
      "b",
      "c",
    ]);
    expect(reorderList(["a", "b"], 1, 1)).toEqual(["a", "b"]);
  });

  it("阶段 2a 落点判定：命中格子或间隙时返回最近格子的 reorder 目标索引", () => {
    expect(resolveDropIntent({ x: 150, y: 40 }, mockSlots, "a")).toEqual({
      kind: "reorder",
      targetIndex: 1,
    });
    // 落在格子 1 与格子 2 之间的间隙，更靠近格子 2
    expect(resolveDropIntent({ x: 235, y: 50 }, mockSlots, "a")).toEqual({
      kind: "reorder",
      targetIndex: 2,
    });
  });

  it("预留阶段 2b 扩展点：开启 allowFolderMerge 后命中其他图标中心返回 merge-folder", () => {
    expect(
      resolveDropIntent({ x: 170, y: 50 }, mockSlots, "a", {
        allowFolderMerge: true,
      }),
    ).toEqual({
      kind: "merge-folder",
      targetId: "b",
      targetIndex: 1,
    });
    // 落在目标格子边缘则仍为 reorder
    expect(
      resolveDropIntent({ x: 125, y: 50 }, mockSlots, "a", {
        allowFolderMerge: true,
      }),
    ).toEqual({
      kind: "reorder",
      targetIndex: 1,
    });
    // 落在自身中心不会合并自身
    expect(
      resolveDropIntent({ x: 50, y: 50 }, mockSlots, "a", {
        allowFolderMerge: true,
      }),
    ).toEqual({
      kind: "reorder",
      targetIndex: 0,
    });
  });

  it("靠近视口上下边缘时计算平滑自动滚动步长", () => {
    expect(computeAutoScrollDelta(65, 60, 600, 64, 14)).toBeLessThan(0);
    expect(computeAutoScrollDelta(595, 60, 600, 64, 14)).toBeGreaterThan(0);
    expect(computeAutoScrollDelta(300, 60, 600, 64, 14)).toBe(0);
  });

  it("拖出文件夹时根据落点相对最近格子中心的位置计算顶层插入索引", () => {
    // 落在格子 0 左半侧 -> 插入索引 0
    expect(resolveDropInsertIndex({ x: 20, y: 40 }, mockSlots)).toBe(0);
    // 落在格子 1 右半侧 -> 插入索引 2
    expect(resolveDropInsertIndex({ x: 200, y: 40 }, mockSlots)).toBe(2);
    // 落在最右侧格子 2 之外 -> 插入索引 3
    expect(resolveDropInsertIndex({ x: 400, y: 40 }, mockSlots)).toBe(3);
    expect(resolveDropInsertIndex({ x: 10, y: 10 }, [])).toBe(0);
  });
});
