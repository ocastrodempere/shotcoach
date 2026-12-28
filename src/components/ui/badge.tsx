import * as React from 'react';
import { cn } from '@/lib/utils';

/**
 * shadcn/ui Badge — the product's canonical pill (design system v1).
 *
 * Consolidates the 15+ hand-rolled chip implementations (admin-platform's
 * StatusPill/Chip, RoleChip, the fantasy badges, …) that all share the same
 * raw substrate (`rounded-full px-2 py-0.5 text-2xs font-semibold` ×75).
 * Tones map onto the semantic palettes already defined in globals.css.
 *
 * `dot` renders the leading status dot (admin-platform's StatusPill idiom).
 * Standard span attributes (`title`, `aria-*`…) pass through.
 */
type BadgeTone = 'neutral' | 'brand' | 'success' | 'warning' | 'danger' | 'info';

/**
 * @systomic-allow tone neutral brand success warning danger info
 * @systomic-disallow className bg-* text-* rounded-* border-*
 * @systomic-allow style none
 */

const BADGE_TONES: Record<BadgeTone, string> = {
  neutral: 'bg-slate-100 text-slate-600 dark:bg-slate-700 dark:text-slate-300',
  brand: 'bg-brand-50 text-brand-700 dark:bg-brand-950/50 dark:text-brand-300',
  success: 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300',
  warning: 'bg-amber-50 text-amber-700 dark:bg-amber-950/50 dark:text-amber-300',
  danger: 'bg-rose-50 text-rose-700 dark:bg-rose-950/50 dark:text-rose-300',
  info: 'bg-sky-50 text-sky-700 dark:bg-sky-950/50 dark:text-sky-300',
};

const DOT_TONES: Record<BadgeTone, string> = {
  neutral: 'bg-slate-400 dark:bg-slate-500',
  brand: 'bg-brand-500',
  success: 'bg-emerald-500',
  warning: 'bg-amber-500',
  danger: 'bg-rose-500',
  info: 'bg-sky-500',
};

export interface BadgeProps extends React.HTMLAttributes<HTMLSpanElement> {
  tone?: BadgeTone;
  dot?: boolean;
}

export function Badge({
  tone = 'neutral',
  dot = false,
  className,
  children,
  ...props
}: BadgeProps) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-2xs font-semibold whitespace-nowrap',
        BADGE_TONES[tone],
        className,
      )}
      {...props}
    >
      {dot ? (
        <span
          className={cn('h-1.5 w-1.5 shrink-0 rounded-full', DOT_TONES[tone])}
          aria-hidden="true"
        />
      ) : null}
      {children}
    </span>
  );
}
