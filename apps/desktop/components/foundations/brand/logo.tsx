import { cx } from "@/utils/cx";

/** EnvPilot mark: a rounded tile with a terminal caret. */
export function Logo({ size = 32, className }: { size?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      aria-label="EnvPilot"
      role="img"
      className={cx("shrink-0 text-accent-500", className)}
    >
      <rect width="32" height="32" rx="9" fill="currentColor" />
      <path
        d="M11.5 11.5L16 16L11.5 20.5"
        stroke="var(--color-background-full)"
        strokeWidth="2.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M17.5 20.5H21.5"
        stroke="var(--color-background-full)"
        strokeWidth="2.4"
        strokeLinecap="round"
      />
    </svg>
  );
}
