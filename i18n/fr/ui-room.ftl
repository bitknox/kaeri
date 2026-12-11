room-line-still-reconnecting = { $count ->
    [one] Reconnexion en cours ({ $count }) : { $names }
    [many] Reconnexion en cours ({ $count }) : { $names }
   *[other] Reconnexion en cours ({ $count }) : { $names }
 }
room-line-moved-to = { $name } a déplacé le salon à { $at }
room-line-you-moved-to = Vous avez déplacé le salon à { $at }
room-state-catching-up = Rattrapage en cours
room-member-kind-mac = Mac
room-member-kind-iphone = iPhone
room-member-kind-ipad = iPad
room-member-kind-android-phone = Téléphone Android
room-member-kind-android-tablet = Tablette Android
room-member-kind-android-tv = Android TV
room-member-kind-linux = Ordinateur Linux
room-member-kind-windows = PC Windows
room-member-kind-terminal = Ordinateur
room-guest-name = Invité
room-bar-label = { $show }, vous regardez avec { $names }
room-chat-picked-up = { $name } a relancé le salon · Épisode { $episode }
room-chat-you-picked-up = Vous avez relancé le salon · Épisode { $episode }
room-chat-paused-for-reconnecting = En pause pour { $names } · reconnexion
room-chat-name-changed = { $old } s’appelle maintenant { $name }
room-chat-you-name-changed = Vous êtes maintenant { $name }
room-name-title = Votre nom dans les salons
room-name-line = Tout le monde dans le salon voit ce nom, et vos liens d’invitation l’incluent.
room-name-empty = Laissé vide, les autres voient { $device }.
room-name-count = { $count } / { $max }
room-name-change = Changer de nom…
room-name-save = Enregistrer
room-name-field = Nom
room-name-own-hint = Changer de nom
room-name-tv-ok-hint = OK pour changer de nom
room-invited-as = Les autres vous voient comme { $name }
room-invited-as-change = Changer
room-invited = Vous avez une invitation
room-chat-seen-as = Les autres dans le salon vous voient comme { $name }.
room-chat-set-name = Choisir un nom
