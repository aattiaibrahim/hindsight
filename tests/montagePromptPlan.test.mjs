import test from 'node:test';
import assert from 'node:assert/strict';
import { reconcileMusicRequest, validateMontagePromptPlan } from '../src/montagePromptPlan.ts';

test('accepts supported editor settings and trims explanations', () => {
  assert.deepEqual(validateMontagePromptPlan({ transition: 'fade', songVolumeDb: -12, explanation: '  A quiet fade  ' }),
    { transition: 'fade', songVolumeDb: -12, explanation: 'A quiet fade' });
});
test('repairs a clear music-only request without changing gameplay volume', () => {
  const plan = { explanation: 'Fade and lower music', transition: 'fade', clipVolumeDb: -20 };
  assert.deepEqual(reconcileMusicRequest(plan, 'Fade between clips and make the music quieter', true, -6), { explanation: plan.explanation, transition: 'fade', songVolumeDb: -12 });
  assert.equal(reconcileMusicRequest(plan, "Don't make the music quieter", true, -6), plan);
  assert.equal(reconcileMusicRequest(plan, 'Lower the music and clip audio', true, -6), plan);
  assert.equal(reconcileMusicRequest(plan, 'Lower the music', false, -6), plan);
});
test('rejects invented actions and unsafe values', () => {
  for (const value of [null, [], { explanation: 'x' }, { transition: 'zoom', explanation: 'x' },
    { transition: 'cut', code: 'alert(1)', explanation: 'x' }, { songVolumeDb: 11, explanation: 'x' },
    { clipVolumeDb: NaN, explanation: 'x' }, { transition: 'cut', explanation: '' }]) {
    assert.equal(validateMontagePromptPlan(value), null);
  }
});
