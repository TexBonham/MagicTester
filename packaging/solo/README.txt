MTG SOLO SIMULATOR

Play your own Commander decks against one to three opponents who only play
lands, unless you add events (see below). Or let a bot play a deck hundreds of
times and see how it wins. It runs on this computer, in your web browser.


START

1. Unzip first: right-click the zip file and choose "Extract All".
2. In the new folder, double-click start.bat. A black window opens, and then
   the app opens in your browser. Choose "Solo Practice" or "Bot Testing"
   there.
3. Keep the black window open while you play. Close it to stop.


IF WINDOWS STOPS IT

Windows doesn't know this program, so it may show a warning. Click "More info",
then "Run anyway".

Smart App Control, on some Windows 11 computers, has no such button. While it is
on, the program can't run. You can turn it off in Windows Security, under "App &
browser control". That turns it off for every program, and on some versions of
Windows you can't turn it on again without reinstalling Windows.


THE TABLE

Your permanents lie in four rows: creatures that can attack, creatures that are
new or tapped, everything else, and your lands. Equal cards form one pile with a
number. Each opponent is a line at the top. On the right you always find the card
you point at, what the game asks you, the stack and the log.

- Click a card in your hand to play it. Your lands are tapped for you.
- To attack, click "Attack", then an opponent, then the creatures you send there.
  Click the number of a pile to send only some of it. "Attack with everything"
  sends all that are left. Then click "Confirm attack".
- Click an opponent's line to see its permanents, graveyard and exile.
- "Undo" takes back your last step. Click it again to go back further.
- Yellow edge: you can use this card now. Blue edge: an opponent's spell is aimed
  at it, or you can choose it. Orange edge: it attacks or blocks.

If you like the old board better, click "Solo", then "Classic board". "Table
view" in the same menu brings the table back, even in the middle of a turn. In a
browser window smaller than 1180 x 640 you always get the classic board.


PRACTISE AGAINST A BOARD WIPE

An opponent can cast a real card at you after a turn you pick, for example a
board wipe after your turn 7. It doesn't have to be in anyone's deck.

1. On the "Solo Practice" page, under "Events (optional)", click "Add event".
2. Choose the turn and what happens: "Board wipe", "Remove my commander",
   "Destroy an artifact or enchantment", or "Something else" for a card you
   name. The others start with a card that fits, and you can change it.
3. Start the game as always. The page keeps your events for the next one.

The turns are your own turns, not the turn number of the game. When the turn
you picked is over, the next opponent casts the card in its main phase. If
there is nothing to target yet, for example because your commander isn't on
the battlefield, the next opponent tries again.

The game always stops while the event's spell is on the stack. Answer it, or
click "Resolve".

Two events are counterspells. After the turn you picked, "Counter my commander"
waits until you cast your commander, and "Counter my next spell" until you cast
any spell. The next opponent then answers it at once. With turn 0 they wait
from the start of the game.

To see your events during a game, click "Solo", then "Events". The list says
which ones are still to come and which were cast.


TEST A DECK WITH THE BOT

A bot plays your deck many times. Then you see in which turn it usually wins,
how it wins, and which cards stay in the hand.

1. On the start page, choose "Bot Testing". Click your deck, or import one.
2. Choose how many games and how many opponents. You can add events here too,
   for example a board wipe. This page keeps its own list of them.
3. Click "Run". If the button says "Run anyway", some cards may not work. The
   page says more about it, and you can run the deck all the same.
   You can close the page now, but keep the black window open. If you close the
   window, the run stops. The games it has finished are kept.
4. When all games are played, click "See the results". Later you find the run
   under "Earlier runs". Click "Open" there.

A game counts as "no win" when your deck hasn't won by its own turn 20.

To compare two runs, tick both under "Earlier runs" and click "Compare". Game 1
is shuffled the same way in every run, game 2 as well, and so on. So luck plays
a smaller part, and you see better what a change does:

- What does an event cost? Run a deck once without the event and once with it.
- Is a new version of a deck better? Import it under a name of its own, for
  example "Goblins 2", and run both. The page names the cards that differ.

After you get a newer version, run the deck again before you compare. The bot
may play the same game differently in another version. The page then shows the
difference, but can't say that it comes from an event or a game plan.

To watch a game, open a run and go down to "Games". "Watch" shows the game step
by step or turn by turn. It works only for runs made by the version you have.

500 games against one opponent take some minutes. Against three opponents it can
be much longer, up to about 40 minutes on a computer with eight cores. The bot
uses all cores but one, so other programs are slower meanwhile. "Stop" ends a
run early.

The runs are not kept in the browser but in this folder on your computer:

   %LOCALAPPDATA%\MTG Solo Simulator\bot-runs

To open it, press the Windows key and R, type that line and press Enter. To
delete a run, click "Delete" beside it under "Earlier runs". To delete all of
them, close the black window and delete the folder.


GIVE THE BOT A GAME PLAN

The bot plays every deck in the same way until you tell it how yours wins. On
the "Bot Testing" page, choose your deck and go down to "Game plan".

1. Click "Suggest a plan". The program reads your deck and writes a first list
   of rules. Check it: you know your deck best.
2. Click "Add a rule" for more. Choose what the bot should do, then the card:
   - "Find first": what it takes when it searches your library.
   - "Use every turn": it pays for this card's ability on each of its turns.
   - "Play early": it casts the card as soon as it can.
     A card that only answers something, such as removal or protection, still
     waits until there is something to answer.
   - "Save until": the card stays in hand until it beats an opponent, until X
     is big enough, until you have enough creatures, or until a turn you pick.
     The first three may never happen. So if the bot could pay for the card in
     three of its turns and had nothing else to cast, it casts it anyway.
   - "Spare mana": after its attack, it spends the mana that no card in hand
     can use on this card's ability, but not mana that a card lets it keep.
   - "Stop at life": it doesn't use the card's ability at that life or less.
3. The arrow moves a rule up, the cross removes it. When two rules contradict
   each other, the higher one wins.
4. Choose "With the game plan" and click "Run".

A plan can have up to 100 rules. The bot chooses the moment itself for abilities
that make mana, and with "Spare mana" for bonuses that last until end of turn.

Does the plan help? Run the deck once with "Without it" and once with "With the
game plan", then compare the two runs. The page says how many turns the plan
brings.

The plan is saved with your deck, in your browser and in a backup of your decks.
It stays when you change the deck. The page then names the cards that are not in
the deck any more, and the bot skips them. A deck from a deck list that updates
itself can't keep a plan: it is gone when you close the tab, unless you save the
deck as your own before that.


YOUR DECKS, GAMES AND REPORTS

The app's address is http://localhost:5180. Your decks, your games and your
reports of wrong cards are kept in the browser you play in, at that address. If
you clear the browser's data for it, they are deleted. In another browser you
won't see them.

To back up your decks, open "Settings", then "Data", and click "Export
backup...". You get a file with your decks and settings. "Import backup..." in
the same place reads it again. Games, reports and the bot's runs are not in that
file.


WHEN A CARD IS WRONG

In the game, click "Solo", then "This card is wrong". Choose the card and click
"Save report". To get your reports as a file, open the same window again and
click "Download all reports".

A game of the bot that you watch has no "Solo" menu. When a card goes wrong
there, play it in Solo Practice and report it from that game.


GET A NEWER VERSION

1. Finish the game you are playing. A newer version may not be able to open it.
2. Close the black window of the old version.
3. Unzip the new folder anywhere and double-click the start.bat in it. Use the
   same browser as before. Your decks are still there, and so are the bot's
   runs. You can't watch the games of those older runs any more.


WHAT IT USES THE INTERNET FOR

- Card pictures and mana symbols come from Scryfall (scryfall.io, scryfall.com).
- The list of those pictures, the sounds, the ready-made decks and the news come
  from data.phase-rs.dev.
- When you import a deck by its link, the link goes to lobby.phase-rs.dev, which
  fetches the deck from Moxfield or Archidekt.

These sites see that you ask for these things, as every website does. In solo
practice and bot testing nothing about your play is sent anywhere: not your
games, not your reports, not the bot's runs, not your game plans, and no usage
statistics.


KNOWN LIMITS

- Not every card works yet. Before a game, the app names the cards in your deck
  that it knows may not work.
- The bot is no strong player, also with a game plan, so you may well win sooner
  than it does. Compare its runs with each other, but don't judge the speed of
  your deck by them.
- The app warns you before a payment takes your last life, but not always. There
  is no warning when you raise the count of a combo above the suggested one, or
  when you yourself tap a land that costs life. There is none either when a card
  - says "pay X life",
  - lets you pay life instead of its whole mana cost,
  - always costs life on top of its mana,
  - has an ability that costs life and that you use from your hand or graveyard.
