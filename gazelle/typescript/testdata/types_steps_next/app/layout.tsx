import type { ReactNode } from "react";

export default function Layout(props: LayoutProps<"/">): ReactNode {
	return <div>{props.children}</div>;
}
