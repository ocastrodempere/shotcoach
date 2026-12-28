import * as React from 'react';
import type { LucideIcon } from 'lucide-react';
import { cn } from '@/lib/utils';

/**
 * shadcn/ui Card — the product's canonical surface (design system v1).
 *
 * Consolidates the most-duplicated pattern in the app (`rounded-2xl border
 * border-slate-200 bg-white …` ×106 plus the rounded-xl flavour ×201, pasted
 * by hand as `Surface` in admin-platform, `card` in quiniela, `Card` in
 * stats-shared and inline everywhere else).
 *
 * `Card` is the plain surface; `CardHead` composes the title row with the
 * title/subtitle/action API proven in espai-equip's stats `Card`. Content
 * padding stays with the caller (p-4/p-5) so dense and airy panels can share
 * the primitive.
 */
/**
 * @systomic-disallow className bg-* border-* rounded-* shadow-* ring-*
 * @systomic-allow style none
 */
const Card = React.forwardRef<HTMLDivElement, React.HTMLAttributes<HTMLDivElement>>(
  ({ className, ...props }, ref) => (
    <div
      ref={ref}
      className={cn('rounded-card border border-line bg-surface shadow-sm', className)}
      {...props}
    />
  ),
);
Card.displayName = 'Card';

function CardHead({
  title,
  subtitle,
  action,
  icon: Icon,
  className,
}: {
  readonly title: React.ReactNode;
  readonly subtitle?: React.ReactNode;
  readonly action?: React.ReactNode;
  /** Optional leading lucide icon, rendered in a brand-tinted square. */
  readonly icon?: LucideIcon;
  readonly className?: string;
}) {
  return (
    <div className={cn('flex items-start justify-between gap-3', className)}>
      <div className="flex min-w-0 items-start gap-3">
        {Icon ? (
          <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-control bg-brand-50 text-brand-600 dark:bg-brand-950/40 dark:text-brand-300">
            <Icon className="h-4.5 w-4.5" aria-hidden="true" />
          </span>
        ) : null}
        <div className="min-w-0">
          <h3
            className="truncate text-sm font-bold text-ink"
            title={typeof title === 'string' ? title : undefined}
          >
            {title}
          </h3>
          {subtitle ? (
            <p className="mt-0.5 text-xs [overflow-wrap:anywhere] text-ink-soft">{subtitle}</p>
          ) : null}
        </div>
      </div>
      {action ? <div className="max-w-[45%] shrink-0">{action}</div> : null}
    </div>
  );
}

export { Card, CardHead };
