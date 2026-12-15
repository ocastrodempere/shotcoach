import * as React from 'react';
import { cn } from '@/lib/utils';
import { Loader2 } from 'lucide-react';

/**
 * shadcn/ui Button — the product's canonical button (design system v1).
 *
 * Consolidates the three idioms the app had been duplicating by hand
 * (admin-platform's `ui-styles.ts` constants, quiniela's `ui.ts` and
 * ConfirmModal's inline pair) into one primitive:
 *   - 44px touch target on phones, compact from `sm:` up.
 *   - `rounded-xl` controls (see the shape conventions in globals.css).
 *   - Press feedback `active:scale-[0.98]` (ConfirmModal's battle-tested
 *     squish), collapsing under reduced motion.
 *   - `loading`: a fixed 16px spinner appears before the label — the box
 *     never changes size, the label never swaps, clicks are swallowed and
 *     `aria-busy` / `aria-disabled` describe the wait. The spinner inherits
 *     the current text color (white on filled variants, brand elsewhere).
 *     Adapted from CB Prat Lab's Button: lucide spinner instead of its
 *     workspace-coupled BasketLoader.
 *   - i18n-agnostic: children carry the copy.
 *
 * Variants: primary (brand fill), secondary (bordered surface), ghost
 * (borderless), danger (filled destructive), text (inline action), the
 * three outlined status tones. Sizes: md (default), sm, lg, xs, icon (square;
 * `icon-pill` gets the rounded-full treatment and `fab` is its 56px version).
 *
 * The five heights (24/32/44/48/56) are the control scale in
 * `design/control-sizes.ts` and a size outside it is a ratchet regression —
 * do not add another one here, and do not size a button from the call site
 * (`h-10`, `h-9`, …) instead of picking a size.
 */
type ButtonVariant =
  | 'primary'
  | 'secondary'
  | 'ghost'
  | 'plain'
  | 'danger'
  | 'warning'
  | 'text'
  | 'outline-danger'
  | 'outline-warning'
  | 'outline-success'
  | 'successSoft';
type ButtonSize = 'xs' | 'sm' | 'md' | 'lg' | 'icon' | 'icon-pill' | 'fab';

const BUTTON_BASE =
  'inline-flex max-w-full shrink-0 cursor-pointer items-center justify-center gap-2 rounded-control text-sm font-semibold transition-[color,background-color,border-color,box-shadow,transform] active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand-400 focus-visible:ring-offset-2 disabled:pointer-events-none disabled:opacity-60 motion-reduce:active:scale-100 dark:focus-visible:ring-offset-slate-900';

const BUTTON_VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-brand-500 text-white shadow-sm hover:bg-brand-600',
  secondary:
    'border border-brand-text/25 bg-brand-surface text-brand-text shadow-sm hover:border-brand-text/40 hover:bg-brand-100 dark:border-brand-text/30 dark:bg-brand-surface/40 dark:text-brand-200 dark:hover:bg-brand-surface/60',
  ghost: 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-700/60',
  // Unstyled surface: the primitive supplies box, focus and press feedback;
  // call-site classes own the painting (nav rails, calendar pills). Surface
  // tokens come from the caller, never from this variant.
  plain: '',
  danger: 'bg-rose-600 text-white shadow-sm hover:bg-rose-700',
  warning: 'bg-warning-700 text-white shadow-sm hover:bg-warning-800',
  text: 'inline-flex items-center gap-1 rounded-md text-xs font-semibold text-slate-700 underline-offset-2 hover:underline focus-visible:ring-2 focus-visible:ring-brand-400 focus-visible:outline-none disabled:opacity-60 dark:text-slate-300',
  'outline-danger':
    'border border-rose-200 bg-white text-rose-700 shadow-sm hover:bg-rose-50 dark:border-rose-900/60 dark:bg-slate-800 dark:text-rose-300 dark:hover:bg-rose-950/30',
  'outline-warning':
    'border border-amber-300 bg-white text-amber-700 shadow-sm hover:bg-amber-50 dark:border-amber-800 dark:bg-slate-800 dark:text-amber-300 dark:hover:bg-amber-950/30',
  successSoft:
    'border border-emerald-300 bg-emerald-50 text-emerald-700 hover:bg-emerald-100 dark:border-emerald-700 dark:bg-emerald-900/30 dark:text-emerald-300',
  'outline-success':
    'border border-emerald-300 bg-white text-emerald-700 shadow-sm hover:bg-emerald-50 dark:border-emerald-800 dark:bg-slate-800 dark:text-emerald-300 dark:hover:bg-emerald-950/30',
};

const BUTTON_SIZES: Record<ButtonSize, string> = {
  // 24 and 32 keep their 44px tap target with the ::after halo instead of
  // growing the visible box (see design/control-sizes.ts).
  xs: 'relative min-h-6 px-2 py-1 text-xs after:absolute after:-inset-2.5',
  sm: 'relative min-h-8 px-2.5 py-1.5 text-xs after:absolute after:-inset-1.5',
  md: 'min-h-11 px-3.5 py-2 text-sm',
  lg: 'min-h-12 px-4 py-2.5 text-sm',
  icon: 'h-11 w-11',
  'icon-pill': 'h-11 w-11 rounded-full',
  fab: 'h-14 w-14 rounded-full',
};

interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** Fully-rounded ends (pill actions on cards/sheets). */
  pill?: boolean;
  /** In-flight action: spinner slot + click guard + `aria-busy`. */
  loading?: boolean;
}

/** Class builder shared by `Button` and anchors styled as buttons. */
export function buttonVariants(input: {
  variant?: ButtonVariant;
  size?: ButtonSize;
  pill?: boolean;
  className?: string;
} = {}) {
  const { variant = 'primary', size = 'md', pill, className } = input;
  return cn(
    BUTTON_BASE,
    BUTTON_VARIANTS[variant],
    // The text variant is an inline action with its own compact box — button
    // sizes (44px targets) don't apply to it.
    variant === 'text' ? null : BUTTON_SIZES[size],
    pill && 'rounded-full',
    className,
  );
}

/**
 * @systomic-allow className placement sizing layout flex flex-col flex-row items-* justify-* gap-* text-left text-center text-right cursor-pointer select-none
 * @systomic-allow style none
 * @systomic-allow variant primary secondary ghost plain danger warning text outline-danger outline-warning outline-success successSoft
 * @systomic-allow size xs sm md lg icon icon-pill fab
 */
const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  (
    {
      className,
      variant = 'primary',
      size = 'md',
      pill,
      type = 'button',
      loading = false,
      disabled,
      onClick,
      children,
      ...props
    },
    ref,
  ) => (
    <button
      ref={ref}
      type={type}
      disabled={disabled}
      aria-busy={loading || undefined}
      aria-disabled={loading || disabled || undefined}
      onClick={(event) => {
        if (loading) {
          event.preventDefault();
          return;
        }
        onClick?.(event);
      }}
      className={buttonVariants({
        variant,
        size,
        pill,
        className: cn(loading && 'opacity-60', className),
      })}
      {...props}
    >
      {loading && <Loader2 className="h-4 w-4 shrink-0 animate-spin" aria-hidden="true" />}
      {children}
    </button>
  ),
);
Button.displayName = 'Button';

export { Button, BUTTON_SIZES };
