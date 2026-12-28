// Branded startup/loading screen with real initialization stages, percentage progress,
// elapsed time and an explicit error/retry path. Shown while the worker compiles wasm,
// parses the campaign pack, builds or restores the world.

import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { MirrorState } from '../sim/mirror';
import { BrandMark } from './brandMark';
import { Icon } from './icons';

const STEPS: Array<{ id: string; stageKeys: string[]; labelKey: string }> = [
  { id: 'data', stageKeys: ['starting', 'pack'], labelKey: 'boot.step.data' },
  { id: 'engine', stageKeys: ['engine'], labelKey: 'boot.step.engine' },
  { id: 'world', stageKeys: ['world', 'restore'], labelKey: 'boot.step.world' },
  { id: 'ready', stageKeys: ['build', 'ready'], labelKey: 'boot.step.ready' },
];

function stepIndexFor(stage: string): number {
  const idx = STEPS.findIndex((step) => step.stageKeys.includes(stage));
  return idx < 0 ? 0 : idx;
}

export function StartupScreen(props: {
  state: MirrorState;
  error: string | null;
  onRetry: () => void;
  onDismissError?: () => void;
}) {
  const { state, error, onRetry } = props;
  const { t } = useI18n();
  const [elapsed, setElapsed] = useState(0);
  const failed = !!error || state.status === 'error';
  const activeIdx = failed ? -1 : stepIndexFor(state.bootStage);
  const progress = failed ? 100 : Math.max(4, Math.min(100, state.bootProgress || 4));

  useEffect(() => {
    const started = performance.now();
    const timer = window.setInterval(() => setElapsed((performance.now() - started) / 1000), 200);
    return () => window.clearInterval(timer);
  }, [state.bootStage === 'starting']);

  return (
    <div className="startup-backdrop" role="dialog" aria-modal="true" aria-label={t('boot.title')} data-testid="startup-screen" data-stage={state.bootStage} data-progress={progress} data-failed={failed ? 'true' : 'false'}>
      <div className="startup-panel">
        <div className="startup-brand">
          <BrandMark size={58} />
          <div>
            <span className="startup-eyebrow">{t('boot.eyebrow')}</span>
            <h1>{t(failed ? 'boot.failedTitle' : 'boot.title')}</h1>
            <p>{t(failed ? 'boot.failedLead' : 'boot.lead')}</p>
          </div>
        </div>

        {!failed && (
          <>
            <div className="startup-progress-wrap">
              <div className="startup-progress-head">
                <span data-testid="startup-stage">{t(`boot.stage.${state.bootStage}`)}</span>
                <b data-testid="startup-percent">{progress}%</b>
              </div>
              <div className="startup-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={progress}>
                <i style={{ width: `${progress}%` }} />
              </div>
              <span className="startup-elapsed mono">{t('boot.elapsed', { seconds: elapsed.toFixed(1) })}</span>
            </div>
            <ol className="startup-steps">
              {STEPS.map((step, i) => (
                <li key={step.id} className={i < activeIdx ? 'done' : i === activeIdx ? 'active' : 'pending'} data-testid={`startup-step-${step.id}`}>
                  <span className="startup-step-dot"><Icon name={i < activeIdx ? 'check' : i === activeIdx ? 'refresh' : 'clock'} size={12} /></span>
                  <span>{t(step.labelKey)}</span>
                </li>
              ))}
            </ol>
            <p className="startup-note">{t('boot.note')}</p>
          </>
        )}

        {failed && (
          <div className="startup-error" role="alert" data-testid="startup-error">
            <strong>{t('boot.errorTitle')}</strong>
            <p className="mono">{state.errorCode ? `${t(state.errorCode)} (${state.errorCode})` : (error ?? t('boot.errorUnknown'))}</p>
            <div className="startup-error-actions">
              <button type="button" className="btn primary" data-testid="startup-retry" onClick={onRetry}>
                <Icon name="refresh" size={14} /> {t('boot.retry')}
              </button>
              {props.onDismissError && (
                <button type="button" className="btn" data-testid="startup-continue-fresh" onClick={props.onDismissError}>
                  {t('boot.startFresh')}
                </button>
              )}
            </div>
            <p className="startup-note">{t('boot.errorNote')}</p>
          </div>
        )}
      </div>
    </div>
  );
}
