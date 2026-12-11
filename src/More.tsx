import { useState } from "react";

/**
 * A setting's one-line description, with a "More" link that opens the full
 * explanation under it. The full text is always in the page (only hidden), so
 * Settings search still finds its words.
 */
export function More({ short, children }: { short: React.ReactNode; children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <small>
        {short}{" "}
        <button
          type="button"
          className="more-toggle"
          aria-expanded={open}
          // Inside a <label>, a click must not also flip the setting's switch.
          onClick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            setOpen((o) => !o);
          }}
        >
          {open ? "Less" : "More"}
        </button>
      </small>
      <small className="more" hidden={!open}>
        {children}
      </small>
    </>
  );
}
