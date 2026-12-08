//! Splits the private working set by owner: each DLL's private pages, private allocations (heaps, stacks, driver
//! memory) and mapped files, so the largest holders at idle are named.

use std::collections::HashMap;

use windows::Win32::{
    Foundation::HANDLE,
    System::{
        Memory::{MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, VirtualQueryEx},
        ProcessStatus::{K32GetMappedFileNameW, K32QueryWorkingSet},
    },
};

const PAGE_SIZE_BYTES: usize = 4096;
const BYTES_PER_MEGABYTE: f64 = 1024.0 * 1024.0;
const TOP_COUNT: usize = 12;

/// Private (not shareable) resident page addresses; bit 8 of a working-set word marks a shareable page.
fn private_page_addresses(process: HANDLE) -> Vec<usize> {
    let mut capacity = 16384usize;
    loop {
        let mut buffer = vec![0usize; capacity + 1];
        let size_bytes = (buffer.len() * size_of::<usize>()) as u32;
        let is_complete = unsafe { K32QueryWorkingSet(process, buffer.as_mut_ptr().cast(), size_bytes).as_bool() };
        let count = buffer[0];
        if is_complete {
            return buffer[1..=count].iter().filter(|word| (*word >> 8) & 1 == 0).map(|word| word & !0xFFF).collect();
        }
        capacity = if count > capacity { count + 1024 } else { capacity * 2 };
    }
}

fn region(process: HANDLE, address: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut information = MEMORY_BASIC_INFORMATION::default();
    let size = size_of::<MEMORY_BASIC_INFORMATION>();
    let written = unsafe { VirtualQueryEx(process, Some(address as *const _), &mut information, size) };
    (written == size).then_some(information)
}

/// The file name (last path part) mapped at `address`, for an image or mapped-file region.
fn mapped_file_name(process: HANDLE, address: usize) -> String {
    let mut buffer = [0u16; 520];
    let length = unsafe { K32GetMappedFileNameW(process, address as *const _, &mut buffer) } as usize;
    let path = String::from_utf16_lossy(&buffer[..length]);
    path.rsplit('\\').next().unwrap_or("(unnamed)").to_string()
}

fn megabytes(pages: usize) -> f64 {
    (pages * PAGE_SIZE_BYTES) as f64 / BYTES_PER_MEGABYTE
}

fn print_top(title: &str, totals: HashMap<String, usize>) {
    let mut rows: Vec<(String, usize)> = totals.into_iter().collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1));
    println!("    {title}:");
    for (name, pages) in rows.into_iter().take(TOP_COUNT) {
        println!("      {:>6.2} MB  {name}", megabytes(pages));
    }
}

pub fn print(process: HANDLE) {
    let addresses = private_page_addresses(process);
    let mut regions: HashMap<usize, (u32, String)> = HashMap::new();
    let (mut image_by_module, mut private_by_allocation, mut mapped_by_file) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    let (mut image_pages, mut private_pages, mut mapped_pages, mut unknown_pages) = (0, 0, 0, 0);
    for address in &addresses {
        let Some(information) = region(process, *address) else {
            unknown_pages += 1;
            continue;
        };
        let allocation_base = information.AllocationBase as usize;
        let (kind, name) = regions.entry(allocation_base).or_insert_with(|| {
            let kind = information.Type.0;
            let name = if kind == MEM_IMAGE.0 || kind == MEM_MAPPED.0 {
                mapped_file_name(process, allocation_base)
            } else {
                format!("allocation at {allocation_base:#x}")
            };
            (kind, name)
        });
        let name = name.clone();
        match *kind {
            kind if kind == MEM_IMAGE.0 => {
                image_pages += 1;
                *image_by_module.entry(name).or_insert(0) += 1;
            }
            kind if kind == MEM_PRIVATE.0 => {
                private_pages += 1;
                *private_by_allocation.entry(name).or_insert(0) += 1;
            }
            kind if kind == MEM_MAPPED.0 => {
                mapped_pages += 1;
                *mapped_by_file.entry(name).or_insert(0) += 1;
            }
            _ => unknown_pages += 1,
        }
    }
    println!(
        "  breakdown of the private working set ({:.1} MB in {} pages):",
        megabytes(addresses.len()),
        addresses.len()
    );
    println!("    private allocations (heaps, stacks, graphics driver) {:.1} MB", megabytes(private_pages));
    println!("    private pages of loaded DLLs and the exe             {:.1} MB", megabytes(image_pages));
    println!("    private pages of mapped files                        {:.1} MB", megabytes(mapped_pages));
    println!("    unclassified                                         {:.1} MB", megabytes(unknown_pages));
    print_top("largest private allocations", private_by_allocation);
    print_top("DLLs and the exe by private pages", image_by_module);
    print_top("mapped files by private pages", mapped_by_file);
}
