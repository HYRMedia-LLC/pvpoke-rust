// Run PvPoke's own JavaScript and write the files that `consumer/engine.rs` writes.
// Usage: node pvpoke-reference.mjs <PvPoke checkout> <output directory> <formats> [<cup>/<cp>...]
// <formats> is the comma-separated list for rosters.txt. Each <cup>/<cp> gets its seven ranking files.
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';

const [checkout, out, formatList, ...ranked] = process.argv.slice(2);
const source = path.join(checkout, 'src');
const engine = [
  'GameMaster.js',
  'pokemon/Pokemon.js',
  'battle/DamageCalculator.js',
  'battle/actions/ActionLogic.js',
  'battle/timeline/TimelineEvent.js',
  'battle/timeline/TimelineAction.js',
  'battle/Battle.js',
];

function write(file, text) {
  const target = path.join(out, file);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, text);
}

// The scripts of a PvPoke page, with a stand-in for jQuery that reads the data files and writes the rankings to `out`.
// `own` makes the page read the scenario rankings of this run, as the second step of PvPoke's ranking does.
function page(ranker, own) {
  const ticks = [];
  const loads = [];
  const read = (url, done) => {
    const file = url.replace(/\?.*$/, '');
    const full = own && file.startsWith('data/rankings/')
      ? path.join(out, file.slice('data/'.length))
      : path.join(source, file);
    if (fs.existsSync(full)) done(JSON.parse(fs.readFileSync(full, 'utf8')));
  };
  const $ = () => ({ eq: () => ({}), insertAfter() {}, length: 0 });
  $.each = (list, f) => list.forEach((v, i) => f(i, v));
  $.getJSON = read;
  $.ajax = ({ type, url, data, success }) => {
    if (type !== 'POST') loads.push(() => read(url, success));
    else write(`rankings/${data.cup}/${data.category}/rankings-${data.league}.json`, data.data);
  };
  const globals = {
    $,
    console: { log() {}, error: console.error },
    host: 'localhost/',
    webRoot: '',
    siteVersion: '1',
    settings: { gamemaster: 'gamemaster', matrixDirection: 'row', hardMovesetLinks: 0 },
    setInterval: (f) => ticks.push(f),
    clearInterval() {},
    window: {},
    document: {},
  };
  // One function holds the scripts: the variables of a vm context are much slower.
  const text = [...engine, ranker].map((f) => fs.readFileSync(path.join(source, 'js', f), 'utf8')).join('\n;\n');
  const names = '{ gm: GameMaster.getInstance(), ranker: RankerMaster.getInstance(), Battle, Pokemon }';
  const run = vm.runInThisContext(`(function (${Object.keys(globals)}) {${text}\n;return ${names};})`);
  const result = run(...Object.values(globals));
  loads.forEach((f) => f());
  return { ...result, read, tick: () => ticks.forEach((f) => f()) };
}

function rosters({ gm, Battle }) {
  return formatList.split(',').map((format) => {
    const [name, cp] = format.split('/');
    const battle = new Battle();
    battle.setCP(Number(cp));
    battle.setCup(name);
    const cup = battle.getCup();
    battle.setLevelCap(cup.levelCap || 50);
    const list = gm.generateFilteredPokemonList(battle, cup.include, cup.exclude);
    return `${format} ${list.map((p) => p.speciesId).join(' ')}\n`;
  }).join('');
}

// A line for each species from `text`, which gets the Pokemon of the species before `initialize`.
function species({ gm, Battle, Pokemon }, cp, text) {
  const battle = new Battle();
  battle.setCP(cp);
  return gm.data.pokemon
    .map(({ speciesId }) => `${speciesId} ${text(new Pokemon(speciesId, 0, battle))}\n`)
    .join('');
}

// The steps of RankerInterface.js: load the overrides and the "all" rankings, then rank.
function rank(file, cupName, cp, own) {
  const { gm, ranker, read, tick } = page(file, own);
  for (const [cup, league] of [['all', 1500], [cupName, cp]]) {
    read(`data/overrides/${cup}/${league}.json`, (d) => ranker.setMoveOverrides(league, cup, d));
  }
  if (!own) for (const league of [1500, 2500, 10000]) gm.loadRankingData({}, 'overall', league, 'all');
  const cup = gm.getCupById(cupName);
  cup.excludeLowPokemon = Boolean(cup.excludeLowPokemon);
  ranker.rankLoop(cp, cup);
  tick();
}

function timed(name, f) {
  const start = Date.now();
  f();
  console.log(`${name}: ${((Date.now() - start) / 1000).toFixed(1)} s`);
}

const first = page('battle/rankers/Ranker.js', false);
timed('rosters', () => write('rosters.txt', rosters(first)));
timed('level 1', () => write('level-1.txt', species(first, 1500, (p) => {
  p.setLevel(1, false);
  p.initialize(false);
  return p.cp;
})));
timed('IVs', () => write('ivs-1500.txt', species(first, 1500, (p) => {
  p.initialize(1500);
  const best = p.generateIVCombinations('overall', 1, 3);
  return best.map((c) => [c.level, c.ivs.atk, c.ivs.def, c.ivs.hp, c.cp].join('/')).join(' ');
})));
for (const format of ranked) {
  const [cup, cp] = format.split('/');
  timed(format, () => {
    rank('battle/rankers/Ranker.js', cup, Number(cp), false);
    rank('battle/rankers/RankerOverall.js', cup, Number(cp), true);
  });
}
