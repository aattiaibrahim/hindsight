import test from 'node:test';
import assert from 'node:assert/strict';
import { addScreenMoment, isReal, keepReasons, pickBest, since } from '../src/montageMoments.ts';

const m = (start, end, score, reasons = ['gunfire']) => ({ at: start + 4, start, end, reasons, score });

test('only the kinds you ticked are kept', () => {
  const both = m(0, 7, 6, ['saved', 'gunfire']);
  assert.deepEqual(keepReasons(both, { sound: true, saves: false }).reasons, ['gunfire']);
  assert.deepEqual(keepReasons(both, { sound: false, saves: true }).reasons, ['saved']);
  assert.equal(keepReasons(m(0, 7, 3, ['mic']), { sound: false, saves: true }), null);
});

test('the strongest moments fill the length, two per clip at most, in play order', () => {
  const found = [
    { clip: 'a', length: 60, order: 0, moment: m(10, 17, 9) },
    { clip: 'a', length: 60, order: 0, moment: m(30, 37, 8) },
    { clip: 'a', length: 60, order: 0, moment: m(50, 57, 7) },
    { clip: 'b', length: 40, order: 1, moment: m(5, 12, 5) },
    { clip: 'c', length: 40, order: 2, moment: m(5, 12, 1) },
  ];
  const picked = pickBest(found, 20);
  assert.deepEqual(picked.map((f) => [f.clip, f.moment.start]), [['a', 10], ['a', 30], ['b', 5]]);
  assert.equal(pickBest(found, 1000).length, 4); // the third from "a" is never taken
});

test('two moments of one clip are never close enough to share footage', () => {
  const found = [
    { clip: 'a', length: 60, order: 0, moment: m(10, 17, 9) },
    { clip: 'a', length: 60, order: 0, moment: m(15, 22, 8) }, // overlaps the first
    { clip: 'a', length: 60, order: 0, moment: m(18, 25, 7) }, // a second after it
    { clip: 'a', length: 60, order: 0, moment: m(30, 37, 6) },
    { clip: 'b', length: 60, order: 1, moment: m(15, 22, 5) }, // another clip: fine
  ];
  assert.deepEqual(pickBest(found, 1000).map((f) => [f.clip, f.moment.start]), [['a', 10], ['a', 30], ['b', 15]]);
});

test('a kill banner joins the sound moment it overlaps', () => {
  const list = addScreenMoment([m(10, 17, 6)], 15, 60, 'ELIMINATED');
  assert.equal(list.length, 1);
  assert.deepEqual(list[0].reasons, ['gunfire', 'screen']);
  assert.equal(list[0].evidence, 'ELIMINATED');
  assert.equal(addScreenMoment([m(10, 17, 6)], 40, 60, 'ACE').length, 2);
});

test('when: today, this week and this month start at midnight', () => {
  const now = new Date(2026, 11, 5, 21, 30);
  assert.equal(since('today', now), new Date(2026, 11, 5).getTime());
  assert.equal(since('week', now), new Date(2026, 10, 29).getTime());
  assert.equal(since('month', now), new Date(2026, 10, 6).getTime());
});

test('only kills, saves, marks and on-screen kills are real moments', () => {
  const m = (reasons) => ({ at: 5, start: 1, end: 8, reasons, score: 3 });
  assert.equal(isReal(m(['gunfire', 'mic'])), false);
  for (const r of ['kill', 'saved', 'marked', 'screen']) assert.equal(isReal(m(['gunfire', r])), true, r);
});
