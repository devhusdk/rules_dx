import kebabcase from "lodash.kebabcase";
import { scoped } from "@scope/pkg/sub";

export const slug: string = kebabcase(scoped);
