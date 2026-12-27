declare module "*.png" {
	const src: string;
	export default src;
}

declare module "*.vue" {
	const component: import("vue").Component;
	export default component;
}
