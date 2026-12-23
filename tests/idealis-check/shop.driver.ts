// Plan 0102: a TypeScript implementation of fixtures/results/shop.ideal,
// whose behaviors return values (#395). argv[2] picks a wrong result:
// "offer" says every offer was bought, "equip" returns the item now held,
// "sell" the coins before the sale and "none-given" no result at all.
import {
  type Config,
  type Domain,
  type Item,
  Items,
  decodeNat,
  decodeOffer,
  serve,
} from "./generated/shop.js";

const fault = process.argv[2] ?? "none";
const price = (item: Item): number => (item === "Bow" ? 1 : 2);

function create(_config: Config): Domain {
  let gold = 3;
  const owned = new Set<Item>();
  let held: Item | undefined;
  return {
    get state() {
      return { gold: decodeNat(gold), owned, held };
    },
    apply(command) {
      switch (command.kind) {
        case "offer": {
          if (owned.has(command.item)) return false;
          const bought = gold >= price(command.item);
          if (bought) {
            gold -= price(command.item);
            owned.add(command.item);
          }
          if (fault === "none-given") return true;
          return { kind: "offer", result: bought || fault === "offer" };
        }
        case "equip": {
          if (!owned.has(command.item)) return false;
          const before = held;
          held = command.item;
          return { kind: "equip", result: fault === "equip" ? held : before };
        }
        case "list":
          return {
            kind: "list",
            result: new Set(Items.filter((item) => !owned.has(item))),
          };
        case "sell": {
          if (!owned.has(command.item) || held === command.item) return false;
          const before = gold;
          gold += price(command.item);
          owned.delete(command.item);
          return {
            kind: "sell",
            result: decodeOffer({
              item: command.item,
              price: fault === "sell" ? before : gold,
            }),
          };
        }
        case "drop":
          if (held === undefined) return false;
          held = undefined;
          return true;
      }
    },
  };
}

serve(create);
