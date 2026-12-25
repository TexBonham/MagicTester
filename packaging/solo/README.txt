MTG SOLO SIMULATOR

Play your own Commander decks against one to three opponents who only play
lands, unless you add events (see below). It runs on this computer, in your web
browser.


START

1. Unzip first: right-click the zip file and choose "Extract All".
2. In the new folder, double-click start.bat. A black window opens, and then
   the app opens in your browser. Choose "Solo Practice" there.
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


YOUR DECKS, GAMES AND REPORTS

The app's address is http://localhost:5180. Your decks, your games and your
reports of wrong cards are kept in the browser you play in, at that address. If
you clear the browser's data for it, they are deleted. In another browser you
won't see them.

To back up your decks, open "Settings", then "Data", and click "Export
backup...". You get a file with your decks and settings. "Import backup..." in
the same place reads it again. Games and reports are not in that file.


WHEN A CARD IS WRONG

In the game, click "Solo", then "This card is wrong". Choose the card and click
"Save report". To get your reports as a file, open the same window again and
click "Download all reports".


GET A NEWER VERSION

1. Finish the game you are playing. A newer version may not be able to open it.
2. Close the black window of the old version.
3. Unzip the new folder anywhere and double-click the start.bat in it. Use the
   same browser as before. Your decks are still there.


WHAT IT USES THE INTERNET FOR

- Card pictures and mana symbols come from Scryfall (scryfall.io, scryfall.com).
- The list of those pictures, the sounds, the ready-made decks and the news come
  from data.phase-rs.dev.
- When you import a deck by its link, the link goes to lobby.phase-rs.dev, which
  fetches the deck from Moxfield or Archidekt.

These sites see that you ask for these things, as every website does. In solo
practice nothing about your play is sent anywhere: not your games, not your
reports, and no usage statistics.


KNOWN LIMITS

- Not every card works yet. Before a game, the app names the cards in your deck
  that it knows may not work.
- The game may say that you can't pay for a spell although you can, when a
  Signet needs mana from another land or creature first. Click that land or
  creature for mana yourself, then cast the spell again.
