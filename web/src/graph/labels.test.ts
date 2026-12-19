import { expect, it } from "vitest";
import { ClickTarget, LabelPlacement } from "./labels";

it("fits labels inside the viewport and reuses available rows on the next frame", () => {
  const labels = new LabelPlacement();
  expect(labels.place(60, 30, 4, 40, 120)).toBe(70);
  expect(labels.place(60, 32, 4, 40, 120)).toBe(10);
  expect(labels.place(60, 32, 4, 40, 120)).toBeNull();
  expect(labels.place(110, 80, 4, 40, 120)).toBe(60);
  labels.clear();
  expect(labels.place(60, 30, 4, 40, 120)).toBe(70);
});

it("selects only visible label bounds and prefers the label drawn last", () => {
  const labels = new LabelPlacement();
  labels.record(0, 70, 30, 40);
  expect(labels.hit(109, 35)).toBe(0);
  expect(labels.hit(90, 39)).toBeNull();
  expect(labels.hit(60, 30)).toBeNull();
  labels.record(1, 90, 30, 40);
  expect(labels.hit(95, 30)).toBe(1);
  labels.clear();
  expect(labels.hit(95, 30)).toBeNull();
});

it("keeps the original double-click target across drawer resizing but separates distant clicks", () => {
  const clicks = new ClickTarget();
  clicks.select(0, 35, 30, false);
  expect(clicks.select(null, 36, 30, true)).toEqual({ id: 0, double: true });
  clicks.select(5, 35, 30, false);
  expect(clicks.select(9, 120, 30, true)).toEqual({ id: 9, double: false });
});
