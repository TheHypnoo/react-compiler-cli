import { memo, useMemo, useCallback } from "react";

export function Header({ title }: { title: string }) {
  return <h1>{title}</h1>;
}

export const Counter = ({ value }: { value: number }) => {
  const doubled = useMemo(() => value * 2, [value]);
  const onClick = useCallback(() => console.log(value), [value]);
  return (
    <button onClick={onClick}>
      {doubled}
    </button>
  );
};

export const MemoizedCard = memo(function Card({ name }: { name: string }) {
  return <div>{name}</div>;
});

function notAComponent() {
  return 42;
}

export default function App() {
  return (
    <main>
      <Header title="Hi" />
      <Counter value={1} />
      <MemoizedCard name="x" />
    </main>
  );
}
