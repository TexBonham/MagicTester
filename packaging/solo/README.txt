MTG SOLO SIMULATOR

Play your own Commander decks against one to three opponents who only play
lands. It runs on this computer, in your web browser.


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
