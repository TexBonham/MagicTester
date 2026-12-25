import type { CardPicture } from "./cardPicture.ts";

/** For `memo`: the same plain values, and a picture that may be a new object as long as it is the same picture. */
export function samePropsAndPicture<Props extends { picture: CardPicture | null }>(before: Props, after: Props): boolean {
  return (Object.keys(after) as (keyof Props)[]).every((prop) =>
    prop === "picture" ? before.picture?.key === after.picture?.key : before[prop] === after[prop]);
}
