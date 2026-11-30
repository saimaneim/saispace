export function Logo({ size = 20, className }: { size?: number; className?: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="80 88 352 336"
      fill="none"
      strokeWidth="36"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
      aria-hidden="true"
    >
      <rect x="216" y="104" width="200" height="200" rx="48" className="stroke-paper" />
      <rect x="96" y="208" width="200" height="200" rx="48" className="stroke-paper" />
      <path d="M234 208H248A48 48 0 0 1 296 256V368" className="stroke-accent" />
    </svg>
  );
}
