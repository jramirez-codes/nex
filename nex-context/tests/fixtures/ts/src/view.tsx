import { helper } from "./util";

/** Renders the text. */
export function render(text: string) {
  return <div>{text}{helper()}</div>;
}

/** A heading. */
export const Title = (props: { text: string }) => <h1>{props.text}</h1>;

/** The page: a component used in JSX is a call. */
export function Page() {
  return <Title text="hi" />;
}
