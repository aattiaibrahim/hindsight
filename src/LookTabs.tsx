import { createContext, useContext } from "react";

/** The pages behind the side menu's "Review". */
export type LookView = "auto" | "totrim" | "cleanup" | "damaged";
export type LookTab = { id: LookView; label: string; n: number; title: string };

/** Which of them there are, and how to open one (App.tsx). */
export const LookContext = createContext<{ tabs: LookTab[]; go: (id: LookView) => void }>({ tabs: [], go: () => {} });

/** Their shared heading: the open page's name, with the others beside it to switch to. */
export function LookTabs({ id }: { id: LookView }) {
  const { tabs, go } = useContext(LookContext);
  return (
    <div className="look-tabs lib-title" role="group" aria-label="Review">
      {tabs.map((t) => {
        const name = <>{t.label}{t.n > 0 && <small>{t.n}</small>}</>;
        return t.id === id ? <h1 key={t.id} title={t.title}>{name}</h1> : <button key={t.id} onClick={() => go(t.id)} title={t.title}>{name}</button>;
      })}
    </div>
  );
}
