import assert from "node:assert/strict";
import test from "node:test";
import { bandsOf, dayAt, marksOf, toList, toRail, yearAtList } from "../src/timelineLayout.ts";

/** Four years with a section nearly every day, newest first, 200 px each. */
function library() {
  const days = [];
  const d = new Date(2026, 11, 20);
  let top = 300;
  while (d.getFullYear() > 2022) {
    days.push({ key: d.toDateString(), year: d.getFullYear(), month: String(d.getMonth()), top });
    top += 200;
    d.setDate(d.getDate() - 1);
  }
  return { days, total: top };
}

test("one year is open, the rest are a label, and nothing piles up", () => {
  const { days, total } = library();
  for (let open = 0; open < 4; open++) {
    const bands = bandsOf(days, total, 700, open);
    assert.deepEqual(bands.map((b) => b.year), [2026, 2025, 2024, 2023]);
    assert.equal(bands.reduce((s, b) => s + b.h, 0), 700);
    const marks = marksOf(days, bands, open);
    const labels = marks.filter((m) => m.text);
    for (let i = 1; i < labels.length; i++) assert.ok(labels[i].y - labels[i - 1].y >= 14, `${labels[i - 1].text} / ${labels[i].text}`);
    for (const y of ["2026", "2025", "2024", "2023"]) assert.ok(labels.some((m) => m.text === y));
    assert.ok(labels.length >= 14, "the open year's months are named");
    const lines = marks.filter((m) => m.kind === "day");
    assert.ok(lines.length > 100 && lines.length < 300);
    assert.equal(new Set(marks.map((m) => m.key)).size, marks.length);
  }
});

test("the rail and the list agree both ways", () => {
  const { days, total } = library();
  const bands = bandsOf(days, total, 700, 1);
  let last = -1;
  for (const d of days) {
    const y = toRail(bands, d.top);
    assert.ok(y > last);
    last = y;
    assert.ok(Math.abs(toList(bands, y) - d.top) < 0.01);
    assert.equal(dayAt(days, d.top), d);
    assert.equal(bands[yearAtList(bands, d.top)].year, d.year);
  }
  assert.equal(toRail(bands, 0), 0);
  assert.equal(Math.round(toRail(bands, total)), 700);
});

test("oldest first, one year, one day and many years all fit", () => {
  const { days, total } = library();
  const up = days.map((d, i) => ({ ...days[days.length - 1 - i], top: d.top }));
  assert.deepEqual(bandsOf(up, total, 700, 0).map((b) => b.year), [2023, 2024, 2025, 2026]);
  const one = bandsOf(days.slice(0, 5), 1300, 700, 0);
  assert.deepEqual([one.length, one[0].h], [1, 700]);
  assert.equal(marksOf(days.slice(0, 1), bandsOf(days.slice(0, 1), 500, 700, 0), 0).length, 1);
  const many = Array.from({ length: 30 }, (_, i) => ({ key: `${i}`, year: 2026 - i, month: "Jan", top: i * 100 }));
  const bands = bandsOf(many, 3000, 500, 3);
  assert.ok(bands[3].h > 250 && bands.every((b) => b.h > 0));
});
