use leptos::prelude::*;

use crate::logic::modes::{
    default_mode_config, mode_option, ParamKind, SessionModeConfig, SessionModeType,
    SESSION_MODE_OPTIONS,
};
use crate::logic::records::{best_for_mode, format_metric, SessionRecord};

#[component]
pub fn SourcePicker(
    on_select_device: Callback<()>,
    mode: RwSignal<SessionModeConfig>,
    records: RwSignal<Vec<SessionRecord>>,
) -> impl IntoView {
    let option = move || mode_option(mode.get().mode_type);
    let param_value = move || {
        let m = mode.get();
        let opt = mode_option(m.mode_type);
        match opt.param_kind {
            ParamKind::Minutes => ((m.duration_ms.unwrap_or(0.0)) / 60_000.0).round() as i64,
            ParamKind::Target => m.target.or(opt.default_target).unwrap_or(0),
            ParamKind::None => 0,
        }
    };
    let handle_param = move |raw: String| {
        let Ok(value) = raw.trim().parse::<f64>() else {
            return;
        };
        if !value.is_finite() {
            return;
        }
        let opt = mode_option(mode.get_untracked().mode_type);
        let mut clamped = value.trunc();
        if let Some(max) = opt.max {
            clamped = clamped.min(max as f64);
        }
        if let Some(min) = opt.min {
            clamped = clamped.max(min as f64);
        }
        let current = mode.get_untracked();
        match opt.param_kind {
            ParamKind::Minutes => mode.set(SessionModeConfig {
                mode_type: current.mode_type,
                target: None,
                duration_ms: Some(clamped * 60_000.0),
            }),
            ParamKind::Target => mode.set(SessionModeConfig {
                mode_type: current.mode_type,
                target: Some(clamped as i64),
                duration_ms: None,
            }),
            ParamKind::None => {}
        }
    };
    let best = move || best_for_mode(&records.get(), mode.get().mode_type).cloned();

    view! {
        <section aria-labelledby="picker-title" class="animate-fade-in-up mx-auto flex w-full max-w-page flex-col gap-5">
            <header class="flex flex-col gap-1">
                <h2 id="picker-title" class="text-xl font-bold text-ink">"Nova sessió de tir"</h2>
                <p class="text-sm text-ink-muted">
                    "Grava la sessió i porta el recompte de tirs mentre llences a cistella."
                </p>
                <p class="text-2xs font-semibold tracking-wide text-ink-muted/80 uppercase">
                    {format!("ShotCoach {}", shotcoach_version::short())}
                </p>
            </header>

            <div class="grid gap-3 md:grid-cols-2 md:gap-4">
                <button
                    type="button"
                    on:click=move |_| on_select_device.run(())
                    class="group flex min-h-48 cursor-pointer flex-col items-start gap-3 rounded-card-lg border border-line/60 bg-surface p-4 text-left shadow-sm transition duration-150 hover:border-brand-text/25 hover:shadow-elevation-1 focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:outline-none active:scale-[0.98] md:p-5 dark:border-line/70 dark:hover:border-brand-text/40"
                >
                    <span class="flex w-full items-start justify-between gap-2">
                        <span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-control bg-brand-50 text-brand-600 dark:bg-brand-950/40 dark:text-brand-300" aria-hidden="true">
                            <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                                <rect width="14" height="20" x="5" y="2" rx="2" ry="2" />
                                <path d="M12 18h.01" />
                            </svg>
                        </span>
                        <span class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-2xs font-semibold whitespace-nowrap text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300">
                            <span class="h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-500" aria-hidden="true"></span>
                            "Disponible"
                        </span>
                    </span>
                    <span class="text-base font-semibold tracking-tight text-ink">"Càmera del mòbil"</span>
                    <span class="text-sm leading-relaxed text-ink-soft">
                        "Grava amb aquest dispositiu, amb vista prèvia i guies de col·locació."
                    </span>
                    <span class="mt-auto inline-flex items-center gap-1.5 text-sm font-semibold text-brand-text">
                        "Grava amb aquest dispositiu"
                        <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-4 w-4 transition-transform group-hover:translate-x-0.5" aria-hidden="true">
                            <path d="M5 12h14" />
                            <path d="m12 5 7 7-7 7" />
                        </svg>
                    </span>
                </button>

                <div class="flex min-h-48 flex-col items-start gap-3 rounded-card border border-line bg-surface p-4 opacity-75 shadow-sm md:p-5" aria-disabled="true">
                    <span class="flex w-full items-start justify-between gap-2">
                        <span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-control bg-surface-sunken text-ink-muted" aria-hidden="true">
                            <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                                <line x1="3" x2="21" y1="22" y2="22" />
                                <line x1="6" x2="6" y1="18" y2="11" />
                                <line x1="10" x2="10" y1="18" y2="11" />
                                <line x1="14" x2="14" y1="18" y2="11" />
                                <line x1="18" x2="18" y1="18" y2="11" />
                                <polygon points="12 2 20 7 4 7" />
                            </svg>
                        </span>
                        <span class="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-2xs font-semibold whitespace-nowrap text-slate-600 dark:bg-slate-700 dark:text-slate-300">
                            "Pròximament"
                        </span>
                    </span>
                    <span class="text-base font-semibold tracking-tight text-ink">"Càmera del pavelló"</span>
                    <span class="text-sm leading-relaxed text-ink-soft">
                        "Només per a la pista central. S'activarà més endavant."
                    </span>
                    <button type="button" disabled class="mt-auto inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-3.5 py-2 text-sm font-semibold text-brand-text opacity-60 shadow-sm">
                        "Pròximament"
                    </button>
                </div>
            </div>

            <div class="flex flex-col gap-3 rounded-card border border-line bg-surface p-4 shadow-sm md:p-5" aria-labelledby="session-mode-title">
                <h3 id="session-mode-title" class="text-base font-semibold tracking-tight text-ink">"Mode de sessió"</h3>
                <label class="flex items-center justify-between gap-3 text-sm text-ink-soft">
                    <span>"Mode"</span>
                    <select
                        aria-label="Mode de sessió"
                        class="min-w-44 rounded-control border border-line bg-surface px-3 py-2 text-sm text-ink"
                        prop:value=move || mode.get().mode_type.as_str().to_string()
                        on:change=move |ev| {
                            let value = event_target_value(&ev);
                            let mode_type = SessionModeType::from_str(&value).unwrap_or(SessionModeType::Libre);
                            mode.set(default_mode_config(mode_type));
                        }
                    >
                        {SESSION_MODE_OPTIONS.iter().map(|o| view! {
                            <option value=o.mode_type.as_str()>{o.label}</option>
                        }).collect_view()}
                    </select>
                </label>
                <Show when=move || option().param_kind != ParamKind::None>
                    <label class="flex items-center justify-between gap-3 text-sm text-ink-soft">
                        <span>{move || option().param_label.unwrap_or("")}</span>
                        <input
                            type="number"
                            aria-label=move || option().param_label.unwrap_or("")
                            class="w-28 rounded-control border border-line bg-surface px-3 py-2 text-sm text-ink"
                            min=move || option().min.map(|v| v.to_string()).unwrap_or_default()
                            max=move || option().max.map(|v| v.to_string()).unwrap_or_default()
                            step=move || option().step.unwrap_or(1).to_string()
                            prop:value=move || param_value().to_string()
                            on:input=move |ev| handle_param(event_target_value(&ev))
                        />
                    </label>
                </Show>
                <p class="text-sm leading-relaxed text-ink-soft">{move || option().description}</p>
                <Show when=move || best().is_some()>
                    <p class="text-sm text-ink-muted">
                        "Rècord en aquest mode: "
                        <span class="font-semibold text-ink">{move || best().map(|r| format_metric(&r)).unwrap_or_default()}</span>
                    </p>
                </Show>
            </div>
        </section>
    }
}
