import { useState } from "react";
import { Icon } from "./icons";

/**
 * A setting's name, with a small "?" that opens its explanation underneath. The
 * explanation is always in the page (only hidden), so Settings search still finds its
 * words. Warnings and live status don't belong in it: put those after it, in plain sight.
 */
export function SettingLabel({ children, help }: { children: React.ReactNode; help?: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const toggle = (e: React.SyntheticEvent) => {
    // Inside a <label>, this mustn't also flip the setting's switch.
    e.preventDefault();
    e.stopPropagation();
    setOpen((o) => !o);
  };
  if (!help) return <span className="set-name">{children}</span>;
  return (
    <>
      <span className="set-name">
        {children}
        {/* Not a <button>: a <label> hands a click on its text to the first one inside it,
            so clicking the setting's name would open this instead of using the setting. */}
        <span
          role="button"
          tabIndex={0}
          className="set-help-btn"
          aria-expanded={open}
          aria-label="What this does"
          title={open ? undefined : "What this does"}
          onClick={toggle}
          onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && toggle(e)}
        >
          <Icon name="help" size={14} />
        </span>
      </span>
      <small className="set-help" hidden={!open}>
        {help}
      </small>
    </>
  );
}
