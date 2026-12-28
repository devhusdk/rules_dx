import type PlainLabel from "./PlainLabel.vue";
import type LabelPage from "./page/LabelPage.vue";
import type WrongType from "./WrongType.vue";

const page: InstanceType<typeof LabelPage>["$props"] = { label: { text: 1 } };
const plain: InstanceType<typeof PlainLabel>["$props"] = { text: 1 };
const wrongType: InstanceType<typeof WrongType>["$props"] = {};

export const props: object[] = [page, plain, wrongType];
