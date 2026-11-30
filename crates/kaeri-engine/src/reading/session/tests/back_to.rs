//! Back to page: offered only after the person's own jump of more than two pages, never for a
//! place the app chose, and gone at the next turn.

use super::*;

/// Two chapters of twelve pages, read in `mode`.
fn twelve_pages_in(store: Store, mode: &str) -> Harness {
    chapters_of(store, mode, [12, 12])
}

/// Two chapters of `pages` pages each, read in `mode`.
fn chapters_of(store: Store, mode: &str, pages: [u8; 2]) -> Harness {
    let h = harness_of(store, "manga", |books| {
        (1..=2)
            .map(|n| {
                let path = books.join(format!("Chapter {n}.cbz"));
                let count = pages[n as usize - 1];
                cbz(&path, count);
                ShelfFile {
                    path: path.display().to_string(),
                    chapter: None,
                    label: format!("Chapter {n}"),
                    volume: None,
                    number_milli: Some(n * 1000),
                    format: "cbz".into(),
                    pages: Some(count.into()),
                    comicinfo: None,
                    source: None,
                }
            })
            .collect()
    });
    h.services.store.set_series_setting(WORK, "mode", Some(mode), true, 2).unwrap();
    h
}

fn twelve_pages(mode: &str) -> Harness {
    twelve_pages_in(Store::open_in_memory().unwrap(), mode)
}

#[tokio::test(start_paused = true)]
async fn a_jump_of_one_or_two_pages_offers_nothing() {
    let mut h = twelve_pages("paged");
    h.open(OpenAt::Start).await;
    h.shown(4, TurnHow::Turn).await;
    h.shown(5, TurnHow::Jump).await;
    h.shown(3, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), []);
}

#[tokio::test(start_paused = true)]
async fn a_jump_of_three_pages_or_more_offers_the_page_it_left_until_the_next_turn() {
    let mut h = twelve_pages("paged");
    h.open(OpenAt::Start).await;
    h.shown(1, TurnHow::Turn).await;
    h.shown(4, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), [Some(2)]);
    // A second jump keeps the first place.
    h.shown(10, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), []);
    h.shown(11, TurnHow::Turn).await;
    assert_eq!(offers(&h.drain()), [None]);
    h.shown(10, TurnHow::Key).await;
    assert_eq!(offers(&h.drain()), []);
}

#[tokio::test(start_paused = true)]
async fn using_it_goes_back_and_takes_it_away() {
    let mut h = twelve_pages("paged");
    h.open(OpenAt::Start).await;
    h.shown(1, TurnHow::Turn).await;
    h.shown(9, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), [Some(2)]);
    h.send(ReaderCommand::BackTo { session: h.session() });
    let said = h.drain();
    assert_eq!(offers(&said), [None]);
    let to = said.iter().find_map(|e| match e {
        ReaderEvent::GoTo { place, .. } => Some(place.clone()),
        _ => None,
    });
    assert_eq!(to.map(|p| (p.chapter.0, p.page)), Some(("1".into(), Some(1))));
    // The app's landing there offers nothing back.
    h.shown(1, TurnHow::Placed).await;
    h.send(ReaderCommand::BackTo { session: h.session() });
    let said = h.drain();
    assert_eq!(offers(&said), []);
    assert!(!said.iter().any(|e| matches!(e, ReaderEvent::GoTo { .. })), "{said:?}");
}

#[tokio::test(start_paused = true)]
async fn a_resume_offers_nothing() {
    let mut h = twelve_pages("paged");
    let mut kept = ReadEvent::new(WORK, "1", 1);
    kept.page = Some(9);
    h.services.store.record_read(&kept, Vec::new()).unwrap();
    let (view, _, _) = h.open(OpenAt::Resume).await;
    assert_eq!(view.start.page, Some(9));
    h.shown(9, TurnHow::Placed).await;
    // Start over is the app's move too.
    h.send(ReaderCommand::StartOver { session: h.session() });
    h.shown(0, TurnHow::Placed).await;
    assert_eq!(offers(&h.drain()), []);
}

#[tokio::test(start_paused = true)]
async fn a_new_layout_offers_nothing() {
    let mut h = twelve_pages("paged");
    h.open(OpenAt::Start).await;
    h.shown(8, TurnHow::Turn).await;
    let session = h.session();
    let wide = ReaderSurface { width_px: 1800, two_pages: true, ..surface() };
    h.send(ReaderCommand::Surface { session, surface: wide });
    h.until(|e| matches!(e, ReaderEvent::Leaves { .. }).then_some(())).await;
    h.shown(4, TurnHow::Placed).await;
    assert_eq!(offers(&h.drain()), []);
}

/// A place this device kept while sync was on stays its own after sync is turned off: opening an
/// earlier chapter stays where asked, with no Moved notice.
#[tokio::test(start_paused = true)]
async fn this_devices_place_from_before_sync_was_off_moves_nothing() {
    let mine = Store::open_in_memory().unwrap();
    mine.sync_enable("phone").unwrap();
    let mut ahead = ReadEvent::new(WORK, "2", 2);
    ahead.page = Some(9);
    mine.record_read(&ahead, Vec::new()).unwrap();
    assert_eq!(kept_device(&mine).as_deref(), Some("phone"), "kept under this device's id");
    mine.sync_disable().unwrap();
    let mut h = twelve_pages_in(mine, "paged");
    let work = WorkId::new(WORK);
    let chapter = Some(ChapterId::new("1"));
    h.send(ReaderCommand::Open { work, chapter, at: OpenAt::Start, surface: surface() });
    h.until(|e| matches!(e, ReaderEvent::Leaves { .. }).then_some(())).await;
    h.shown(0, TurnHow::Placed).await;
    let said = h.drain();
    assert!(
        !said.iter().any(|e| matches!(e, ReaderEvent::GoTo { .. } | ReaderEvent::Moved { .. })),
        "{said:?}"
    );
    assert_eq!(h.reader.session.as_ref().unwrap().chapter().id.as_str(), "1");
}

fn kept_device(store: &Store) -> Option<String> {
    store.read_chapters(WORK).unwrap().into_iter().find(|c| c.chapter == "2")?.device
}

#[tokio::test(start_paused = true)]
async fn another_devices_place_and_going_back_from_it_offer_nothing() {
    let mine = Store::open_in_memory().unwrap();
    mine.sync_enable("phone").unwrap();
    let desk = Store::open_in_memory().unwrap();
    desk.set_sync_clock(|| 4_000_000_000_000);
    desk.sync_enable("desk").unwrap();
    mine.sync_device_add("desk", "Desk", "").unwrap();
    let mut h = twelve_pages_in(mine.clone(), "paged");
    h.open(OpenAt::Start).await;
    h.shown(1, TurnHow::Turn).await;
    let mut ahead = ReadEvent::new(WORK, "1", 2);
    ahead.page = Some(9);
    desk.record_read(&ahead, Vec::new()).unwrap();
    let ops = desk.ops_after(&mine.version_vector().unwrap(), usize::MAX).unwrap();
    mine.apply_ops(ops).unwrap();
    h.synced();
    let to = h
        .until(|e| match e {
            ReaderEvent::GoTo { place, .. } => Some(place.page),
            _ => None,
        })
        .await;
    assert_eq!(to, Some(9));
    h.shown(9, TurnHow::Placed).await;
    h.send(ReaderCommand::GoBack { session: h.session() });
    h.shown(1, TurnHow::Placed).await;
    assert_eq!(offers(&h.drain()), []);
}

/// Another device's place in a copy of the chapter with fewer pages is moved to the same point
/// of the chapter here, as the open's start is: opened there, the reader is not moved back to
/// the other copy's page number.
#[tokio::test(start_paused = true)]
async fn another_devices_place_in_a_shorter_copy_opens_there_with_no_move_back() {
    let mine = Store::open_in_memory().unwrap();
    mine.sync_enable("phone").unwrap();
    let desk = Store::open_in_memory().unwrap();
    desk.set_sync_clock(|| 4_000_000_000_000);
    desk.sync_enable("desk").unwrap();
    mine.sync_device_add("desk", "Desk", "").unwrap();
    // Page 3 of 4 there is page 9 of the 12 here.
    let mut there = ReadEvent::new(WORK, "1", 2);
    there.page = Some(2);
    there.of_pages = Some(4);
    desk.record_read(&there, Vec::new()).unwrap();
    let ops = desk.ops_after(&mine.version_vector().unwrap(), usize::MAX).unwrap();
    mine.apply_ops(ops).unwrap();
    let mut h = twelve_pages_in(mine, "paged");
    let work = WorkId::new(WORK);
    let chapter = Some(ChapterId::new("1"));
    h.send(ReaderCommand::Open { work, chapter, at: OpenAt::Resume, surface: surface() });
    h.until(|e| matches!(e, ReaderEvent::Leaves { .. }).then_some(())).await;
    let start = h.reader.session.as_ref().unwrap().start.page;
    assert_eq!(start, Some(6), "the other copy's page 3 of 4, here");
    let said = h.drain();
    assert!(
        !said.iter().any(|e| matches!(e, ReaderEvent::GoTo { .. } | ReaderEvent::Moved { .. })),
        "{said:?}"
    );
}

/// Opened from inside the reader, a chapter's place kept in a longer copy of it goes to the same
/// point here, as an open from the series page does: page 21 of 24 there is page 11 of the 12
/// here, short of the last page, so the chapter is not counted read on landing.
#[tokio::test(start_paused = true)]
async fn a_place_in_a_longer_copy_opens_at_the_same_point_from_inside_the_reader() {
    let mut h = twelve_pages("paged");
    let mut there = ReadEvent::new(WORK, "2", 1);
    there.page = Some(20);
    there.of_pages = Some(24);
    h.services.store.record_read(&there, Vec::new()).unwrap();
    h.open(OpenAt::Start).await;
    let session = h.session();
    h.send(ReaderCommand::OpenChapter { session, chapter: ChapterId::new("2") });
    let start = h
        .until(|e| match e {
            ReaderEvent::Opened(view) => view.start.page,
            _ => None,
        })
        .await;
    h.shown(start, TurnHow::Placed).await;
    tokio::time::sleep(READ_AFTER * 2).await;
    let read = h.drain().iter().any(
        |e| matches!(e, ReaderEvent::ChapterRead { chapter, .. } if chapter.as_str() == "2"),
    );
    assert_eq!((start, read), (10, false));
}

/// A private read's place, held in memory, is where the chapter opens from inside the reader
/// too, partway into its strip image.
#[tokio::test(start_paused = true)]
async fn a_place_held_in_memory_opens_the_chapter_from_inside_the_reader() {
    let mut h = twelve_pages("strip");
    h.services.privacy.set(true);
    let mut held = ReadEvent::new(WORK, "1", 1);
    held.page = Some(7);
    held.strip_image = Some(7);
    held.strip_offset = Some(0.5);
    h.services.privacy.keep_read(held);
    // Back from chapter 2: a strip flows into the next chapter from its start instead.
    let work = WorkId::new(WORK);
    let chapter = Some(ChapterId::new("2"));
    h.send(ReaderCommand::Open { work, chapter, at: OpenAt::Start, surface: surface() });
    h.until(|e| matches!(e, ReaderEvent::Leaves { .. }).then_some(())).await;
    let session = h.session();
    h.send(ReaderCommand::OpenChapter { session, chapter: ChapterId::new("1") });
    let start = h
        .until(|e| match e {
            ReaderEvent::Opened(view) if view.chapter.id.as_str() == "1" => {
                Some(view.start.clone())
            }
            _ => None,
        })
        .await;
    assert_eq!((start.page, start.strip), (Some(7), Some(StripPos { image: 7, offset: 0.5 })));
}

/// A place a private read held in memory gives way to a read written down once private mode is
/// off: that read is the newer, so Continue and the series page go from it, not from the place
/// held since.
#[tokio::test(start_paused = true)]
async fn a_read_written_after_private_mode_replaces_the_place_held_in_memory() {
    let mut h = twelve_pages("paged");
    h.services.privacy.set(true);
    let mut held = ReadEvent::new(WORK, "1", 1);
    held.page = Some(3);
    h.services.privacy.keep_read(held);
    h.services.privacy.set(false);
    h.open(OpenAt::Start).await;
    h.shown(11, TurnHow::Turn).await;
    h.until(|e| match e {
        ReaderEvent::ChapterRead { chapter, .. } if chapter.as_str() == "1" => Some(()),
        _ => None,
    })
    .await;
    assert!(
        h.services.privacy.read_kept(WORK).is_none(),
        "the older place held in memory goes"
    );
}

/// A place a private read held in memory goes once its chapter is marked read by hand, the
/// mark being the newer; a mark of another chapter, the place's still unread, keeps it.
#[tokio::test(start_paused = true)]
async fn marking_the_chapter_of_a_place_held_in_memory_read_lets_the_place_go() {
    let h = twelve_pages("paged");
    let mut held = ReadEvent::new(WORK, "2", 1);
    held.page = Some(3);
    h.services.privacy.keep_read(held.clone());
    let mark = |chapter: &str| {
        crate::reading::mark_read(
            &h.services,
            WorkId::new(WORK),
            vec![ChapterId::new(chapter)],
            true,
            &h.tx,
        );
    };
    mark("1");
    assert_eq!(h.services.privacy.read_kept(WORK), Some(held), "another chapter keeps it");
    mark("2");
    assert!(h.services.privacy.read_kept(WORK).is_none(), "its own chapter lets it go");
}

/// In a strip the Moved notice counts images, as every other line there does.
#[tokio::test(start_paused = true)]
async fn another_devices_place_in_a_strip_is_an_image() {
    let mine = Store::open_in_memory().unwrap();
    mine.sync_enable("phone").unwrap();
    let desk = Store::open_in_memory().unwrap();
    desk.set_sync_clock(|| 4_000_000_000_000);
    desk.sync_enable("desk").unwrap();
    mine.sync_device_add("desk", "Desk", "").unwrap();
    let mut h = twelve_pages_in(mine.clone(), "strip");
    h.open(OpenAt::Start).await;
    let mut ahead = ReadEvent::new(WORK, "2", 2);
    ahead.page = Some(5);
    desk.record_read(&ahead, Vec::new()).unwrap();
    let ops = desk.ops_after(&mine.version_vector().unwrap(), usize::MAX).unwrap();
    mine.apply_ops(ops).unwrap();
    h.synced();
    h.until(|e| matches!(e, ReaderEvent::Opened(_)).then_some(())).await;
    let said: Vec<&str> = notices(&h.drain()).iter().map(ReadingMsg::id).collect();
    assert_eq!(said, ["reader-moved-number-image"]);
}

/// Another device's place in a later chapter is read by that chapter's own pages, never by the
/// open chapter's: page 10 of 12 there opens page 10 of the 12 here, though the chapter open
/// has 24, short of the last page and so not counted read, and the notice names that page.
#[tokio::test(start_paused = true)]
async fn another_devices_place_in_a_later_chapter_goes_by_that_chapters_pages() {
    let mine = Store::open_in_memory().unwrap();
    mine.sync_enable("phone").unwrap();
    let desk = Store::open_in_memory().unwrap();
    desk.set_sync_clock(|| 4_000_000_000_000);
    desk.sync_enable("desk").unwrap();
    mine.sync_device_add("desk", "Desk", "").unwrap();
    let mut there = ReadEvent::new(WORK, "2", 2);
    there.page = Some(9);
    there.of_pages = Some(12);
    desk.record_read(&there, Vec::new()).unwrap();
    let ops = desk.ops_after(&mine.version_vector().unwrap(), usize::MAX).unwrap();
    mine.apply_ops(ops).unwrap();
    let mut h = chapters_of(mine, "paged", [24, 12]);
    let work = WorkId::new(WORK);
    let chapter = Some(ChapterId::new("1"));
    h.send(ReaderCommand::Open { work, chapter, at: OpenAt::Resume, surface: surface() });
    let start = h
        .until(|e| match e {
            ReaderEvent::Opened(view) if view.chapter.id.as_str() == "2" => view.start.page,
            _ => None,
        })
        .await;
    h.shown(start, TurnHow::Placed).await;
    tokio::time::sleep(READ_AFTER * 2).await;
    let said = h.drain();
    let read = said.iter().any(|e| matches!(e, ReaderEvent::ChapterRead { .. }));
    assert_eq!((start, read), (9, false));
    let moved =
        ReadingMsg::ReaderMovedNumber { chapter: "2".into(), page: 10, device: "Desk".into() };
    assert_eq!(notices(&said), [moved]);
}

#[tokio::test(start_paused = true)]
async fn a_strip_offers_after_a_jump_and_scrolling_to_another_image_takes_it_away() {
    let mut h = twelve_pages("strip");
    let (view, _, _) = h.open(OpenAt::Start).await;
    assert_eq!(view.mode, ReaderMode::Strip);
    let session = h.session();
    let chapter = view.chapter.id.clone();
    let settled = |image| ReaderCommand::StripAt {
        session,
        chapter: chapter.clone(),
        at: StripPos { image, offset: 0.2 },
        foot_visible: false,
    };
    h.send(settled(1));
    h.shown(2, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), [], "one image on");
    h.shown(10, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), [Some(3)]);
    // Settling on the image it landed on keeps it; the next image takes it away.
    h.send(settled(10));
    assert_eq!(offers(&h.drain()), []);
    h.send(settled(11));
    assert_eq!(offers(&h.drain()), [None]);
}

#[tokio::test(start_paused = true)]
async fn the_next_chapter_takes_it_away() {
    let mut h = twelve_pages("paged");
    h.open(OpenAt::Start).await;
    h.shown(1, TurnHow::Turn).await;
    h.shown(9, TurnHow::Jump).await;
    assert_eq!(offers(&h.drain()), [Some(2)]);
    let session = h.session();
    h.send(ReaderCommand::OpenChapter { session, chapter: ChapterId::new("2") });
    h.until(|e| matches!(e, ReaderEvent::Opened(_)).then_some(())).await;
    h.shown(0, TurnHow::Placed).await;
    h.send(ReaderCommand::BackTo { session });
    let said = h.drain();
    assert!(!said.iter().any(|e| matches!(e, ReaderEvent::GoTo { .. })), "{said:?}");
}
