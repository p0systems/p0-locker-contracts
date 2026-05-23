#![no_std]

use {
    core::cmp::Ordering,
    pinocchio::{
        account::RefMut,
        address::declare_id,
        cpi::{Seed, Signer},
        error::ProgramError,
        sysvars::{clock::Clock, rent::Rent, Sysvar},
        AccountView, Address, ProgramResult,
    },
};

#[cfg(not(test))]
pinocchio::no_allocator!();
#[cfg(not(test))]
pinocchio::program_entrypoint!(process_instruction);

declare_id!("CWfQxGphydFcA8YK7HiK4SgEKV36Rn9KdKvZh5QobTEi");

const HEADER_MAGIC: &[u8; 6] = b"P0LKV2";
const HEADER_LEN: usize = 8;
const HEADER_KIND_OFFSET: usize = 6;
const HEADER_VERSION_OFFSET: usize = 7;
const STATE_VERSION: u8 = 1;

pub const GROUP_SEED: &[u8] = b"group";
pub const VAULT_SEED: &[u8] = b"vault";
pub const VAULT_TOKEN_SEED: &[u8] = b"vault_token";
pub const SCHEDULE_SEED: &[u8] = b"schedule";
pub const ORACLE_SEED: &[u8] = b"oracle";
pub const DISTRIBUTOR_SEED: &[u8] = b"distributor";
pub const CLAIM_SEED: &[u8] = b"claim";
pub const KEEPER_SEED: &[u8] = b"keeper";

pub mod instruction {
    pub const CREATE_GROUP: u8 = 0;
    pub const DEPOSIT_VAULT: u8 = 1;
    pub const TOP_UP_VAULT: u8 = 2;
    pub const UNLOCK_VAULT: u8 = 3;
    pub const TRANSFER_RECIPIENT: u8 = 4;
    pub const CREATE_SCHEDULE_ENTRY: u8 = 5;
    pub const CLAIM_SCHEDULE_ENTRY: u8 = 6;
    pub const CREATE_ORACLE_CONDITION: u8 = 7;
    pub const UPDATE_ORACLE_SNAPSHOT: u8 = 8;
    pub const UNLOCK_ORACLE_VAULT: u8 = 9;
    pub const CREATE_KEEPER_RESERVE: u8 = 10;
    pub const MARK_KEEPER_SPEND: u8 = 11;
    pub const CREATE_MERKLE_DISTRIBUTOR: u8 = 12;
    pub const CLAIM_MERKLE: u8 = 13;
    pub const CANCEL_GROUP: u8 = 14;
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountKind {
    Group = 1,
    Vault = 2,
    Schedule = 3,
    Oracle = 4,
    Distributor = 5,
    Claim = 6,
    Keeper = 7,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum LockMode {
    UnlockDate = 0,
    Linear = 1,
    Arbitrary = 2,
    PriceOracle = 3,
    Milestone = 4,
    MerkleDistributor = 5,
}

impl LockMode {
    fn try_from(value: u8) -> Result<Self, ProgramError> {
        match value {
            0 => Ok(Self::UnlockDate),
            1 => Ok(Self::Linear),
            2 => Ok(Self::Arbitrary),
            3 => Ok(Self::PriceOracle),
            4 => Ok(Self::Milestone),
            5 => Ok(Self::MerkleDistributor),
            _ => Err(locker_error(LockerError::InvalidLockMode)),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum LockStatus {
    Active = 0,
    Paused = 1,
    Canceled = 2,
    Completed = 3,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum VaultStatus {
    Active = 0,
    Canceled = 1,
    Drained = 2,
}

#[repr(u32)]
#[derive(Clone, Copy)]
enum LockerError {
    InvalidAmount = 0,
    InvalidSchedule = 1,
    InvalidSplitCount = 2,
    InvalidRecipient = 3,
    MathOverflow = 4,
    LockNotActive = 5,
    UnlockNotAvailable = 6,
    Unauthorized = 7,
    NotCancelable = 8,
    InvalidOracle = 9,
    OracleConditionNotMet = 10,
    InvalidMerkleProof = 11,
    DistributorExpired = 12,
    InvalidLockMode = 13,
    InvalidFlags = 14,
    InvalidTokenProgram = 15,
    Token2022ExtensionUnsupported = 16,
}

#[inline(always)]
fn locker_error(error: LockerError) -> ProgramError {
    ProgramError::Custom(0x5000 + error as u32)
}

macro_rules! require {
    ($condition:expr, $error:expr) => {
        if !$condition {
            return Err(locker_error($error));
        }
    };
}

pub const GROUP_LEN: usize = 311;
const GROUP_CREATOR: usize = 8;
const GROUP_MINT: usize = 40;
const GROUP_TOKEN_PROGRAM: usize = 72;
const GROUP_MODE: usize = 104;
const GROUP_RECIPIENT: usize = 105;
const GROUP_TOTAL_DEPOSITED: usize = 137;
const GROUP_TOTAL_WITHDRAWN: usize = 145;
const GROUP_START_TS: usize = 153;
const GROUP_CLIFF_TS: usize = 161;
const GROUP_END_TS: usize = 169;
const GROUP_RELEASE_PERIOD: usize = 177;
const GROUP_CLIFF_AMOUNT: usize = 185;
const GROUP_AMOUNT_PER_PERIOD: usize = 193;
const GROUP_SPLIT_COUNT: usize = 201;
const GROUP_STATUS: usize = 203;
const GROUP_FLAGS: usize = 204;
const GROUP_ORACLE: usize = 206;
const GROUP_DISTRIBUTOR: usize = 238;
const GROUP_KEEPER: usize = 270;
const GROUP_CREATED_AT: usize = 302;
const GROUP_BUMP: usize = 310;

pub const VAULT_LEN: usize = 124;
const VAULT_GROUP: usize = 8;
const VAULT_TOKEN_ACCOUNT: usize = 40;
const VAULT_RECIPIENT: usize = 72;
const VAULT_DEPOSITED: usize = 104;
const VAULT_WITHDRAWN: usize = 112;
const VAULT_INDEX: usize = 120;
const VAULT_STATUS: usize = 122;
const VAULT_BUMP: usize = 123;

pub const SCHEDULE_LEN: usize = 67;
const SCHEDULE_GROUP: usize = 8;
const SCHEDULE_INDEX: usize = 40;
const SCHEDULE_UNLOCK_TS: usize = 42;
const SCHEDULE_AMOUNT: usize = 50;
const SCHEDULE_CLAIMED: usize = 58;
const SCHEDULE_BUMP: usize = 66;

pub const ORACLE_LEN: usize = 140;
const ORACLE_GROUP: usize = 8;
const ORACLE_AUTHORITY: usize = 40;
const ORACLE_MIN_PRICE: usize = 72;
const ORACLE_MAX_PRICE: usize = 80;
const ORACLE_LAST_PRICE: usize = 88;
const ORACLE_LAST_UPDATED: usize = 96;
const ORACLE_SOURCE_MASK: usize = 104;
const ORACLE_MILESTONE_HASH: usize = 106;
const ORACLE_SATISFIED: usize = 138;
const ORACLE_BUMP: usize = 139;

pub const DISTRIBUTOR_LEN: usize = 145;
const DISTRIBUTOR_GROUP: usize = 8;
const DISTRIBUTOR_VAULT: usize = 40;
const DISTRIBUTOR_ROOT: usize = 72;
const DISTRIBUTOR_TOTAL: usize = 104;
const DISTRIBUTOR_CLAIMED: usize = 112;
const DISTRIBUTOR_CLAIM_COUNT: usize = 120;
const DISTRIBUTOR_START_TS: usize = 128;
const DISTRIBUTOR_END_TS: usize = 136;
const DISTRIBUTOR_BUMP: usize = 144;

pub const CLAIM_LEN: usize = 89;
const CLAIM_DISTRIBUTOR: usize = 8;
const CLAIM_CLAIMANT: usize = 40;
const CLAIM_AMOUNT: usize = 72;
const CLAIM_CLAIMED_AT: usize = 80;
const CLAIM_BUMP: usize = 88;

pub const KEEPER_LEN: usize = 98;
const KEEPER_GROUP: usize = 8;
const KEEPER_AUTHORITY: usize = 40;
const KEEPER_TOTAL_FUNDED: usize = 72;
const KEEPER_TOTAL_SPENT: usize = 80;
const KEEPER_MIN_BALANCE: usize = 88;
const KEEPER_PAUSED: usize = 96;
const KEEPER_BUMP: usize = 97;

#[derive(Clone, Copy)]
enum TokenProgramKind {
    Spl,
    Token2022,
}

const TOKEN_2022_ACCOUNT_TYPE_ACCOUNT: u8 = 2;
const TOKEN_2022_IMMUTABLE_OWNER_EXTENSION: u16 = 7;
const TOKEN_2022_EXTENSION_HEADER_LEN: usize = 4;

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct GroupSnapshot {
    creator: Address,
    mint: Address,
    token_program: Address,
    mode: LockMode,
    recipient: Address,
    total_deposited: u64,
    total_withdrawn: u64,
    start_ts: i64,
    cliff_ts: i64,
    end_ts: i64,
    release_period_seconds: i64,
    cliff_amount: u64,
    amount_per_period: u64,
    split_vault_count: u16,
    status: u8,
    flags: u16,
    oracle_condition: Address,
    merkle_distributor: Address,
    keeper_reserve: Address,
}

#[derive(Clone, Copy)]
struct VaultSnapshot {
    group: Address,
    token_account: Address,
    recipient: Address,
    deposited: u64,
    withdrawn: u64,
    index: u16,
    status: u8,
    bump: u8,
}

#[derive(Clone, Copy)]
struct ScheduleSnapshot {
    group: Address,
    unlock_ts: i64,
    amount: u64,
    claimed: u64,
}

#[derive(Clone, Copy)]
struct OracleSnapshot {
    group: Address,
    authority: Address,
    min_price_e9: u64,
    max_price_e9: u64,
    milestone_hash: [u8; 32],
    satisfied: bool,
}

#[derive(Clone, Copy)]
struct DistributorSnapshot {
    group: Address,
    vault: Address,
    merkle_root: [u8; 32],
    total_amount: u64,
    claimed_amount: u64,
    start_ts: i64,
    end_ts: i64,
}

#[derive(Clone, Copy)]
struct KeeperSnapshot {
    authority: Address,
    min_balance_lamports: u64,
    total_spent: u64,
}

pub fn process_instruction(
    program_id: &Address,
    accounts: &mut [AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    let (&tag, data) = instruction_data
        .split_first()
        .ok_or(ProgramError::InvalidInstructionData)?;
    match tag {
        instruction::CREATE_GROUP => process_create_group(program_id, accounts, data),
        instruction::DEPOSIT_VAULT => process_deposit_vault(program_id, accounts, data),
        instruction::TOP_UP_VAULT => process_top_up_vault(program_id, accounts, data),
        instruction::UNLOCK_VAULT => process_unlock_vault(program_id, accounts, data),
        instruction::TRANSFER_RECIPIENT => process_transfer_recipient(program_id, accounts, data),
        instruction::CREATE_SCHEDULE_ENTRY => {
            process_create_schedule_entry(program_id, accounts, data)
        }
        instruction::CLAIM_SCHEDULE_ENTRY => {
            process_claim_schedule_entry(program_id, accounts, data)
        }
        instruction::CREATE_ORACLE_CONDITION => {
            process_create_oracle_condition(program_id, accounts, data)
        }
        instruction::UPDATE_ORACLE_SNAPSHOT => {
            process_update_oracle_snapshot(program_id, accounts, data)
        }
        instruction::UNLOCK_ORACLE_VAULT => process_unlock_oracle_vault(program_id, accounts, data),
        instruction::CREATE_KEEPER_RESERVE => {
            process_create_keeper_reserve(program_id, accounts, data)
        }
        instruction::MARK_KEEPER_SPEND => process_mark_keeper_spend(program_id, accounts, data),
        instruction::CREATE_MERKLE_DISTRIBUTOR => {
            process_create_merkle_distributor(program_id, accounts, data)
        }
        instruction::CLAIM_MERKLE => process_claim_merkle(program_id, accounts, data),
        instruction::CANCEL_GROUP => process_cancel_group(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn process_create_group(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 117, LockerError::InvalidSchedule);
    let [creator, mint, group, token_program, system_program] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(group)?;
    require_system_program(system_program)?;

    let group_seed = read_bytes_32(data, 0)?;
    let mode = LockMode::try_from(read_u8(data, 32)?)?;
    let recipient = read_address(data, 33)?;
    let start_ts = read_i64(data, 65)?;
    let cliff_ts = read_i64(data, 73)?;
    let end_ts = read_i64(data, 81)?;
    let release_period_seconds = read_i64(data, 89)?;
    let cliff_amount = read_u64(data, 97)?;
    let amount_per_period = read_u64(data, 105)?;
    let split_vault_count = read_u16(data, 113)?;
    let flags = read_u16(data, 115)?;
    let now = Clock::get()?.unix_timestamp;

    require!(
        recipient != Address::default(),
        LockerError::InvalidRecipient
    );
    require!(end_ts > now && end_ts > 0, LockerError::InvalidSchedule);
    require!(flags & !1 == 0, LockerError::InvalidFlags);
    require!(
        split_vault_count > 0 && split_vault_count <= 200,
        LockerError::InvalidSplitCount
    );
    require_token_program_for_mint(token_program, mint)?;

    match mode {
        LockMode::UnlockDate | LockMode::Arbitrary | LockMode::MerkleDistributor => {
            require!(start_ts <= end_ts, LockerError::InvalidSchedule);
        }
        LockMode::Linear => {
            require!(
                start_ts <= cliff_ts && cliff_ts <= end_ts && release_period_seconds > 0,
                LockerError::InvalidSchedule
            );
        }
        LockMode::PriceOracle | LockMode::Milestone => {
            require!(
                cliff_amount == 0 && amount_per_period == 0,
                LockerError::InvalidSchedule
            );
        }
    }

    let (expected_group, bump) = Address::find_program_address(
        &[GROUP_SEED, creator.address().as_ref(), &group_seed],
        program_id,
    );
    require!(
        group.address() == &expected_group,
        LockerError::Unauthorized
    );
    let bump_bytes = [bump];
    let seeds = [
        Seed::from(GROUP_SEED),
        Seed::from(creator.address().as_ref()),
        Seed::from(&group_seed),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    create_program_pda(group, GROUP_LEN, program_id, creator, &[signer])?;

    {
        let mut bytes = init_account(group, AccountKind::Group, GROUP_LEN)?;
        write_address(&mut bytes, GROUP_CREATOR, creator.address());
        write_address(&mut bytes, GROUP_MINT, mint.address());
        write_address(&mut bytes, GROUP_TOKEN_PROGRAM, token_program.address());
        write_u8(&mut bytes, GROUP_MODE, mode as u8);
        write_address(&mut bytes, GROUP_RECIPIENT, &recipient);
        write_u64(&mut bytes, GROUP_TOTAL_DEPOSITED, 0);
        write_u64(&mut bytes, GROUP_TOTAL_WITHDRAWN, 0);
        write_i64(&mut bytes, GROUP_START_TS, start_ts);
        write_i64(&mut bytes, GROUP_CLIFF_TS, cliff_ts);
        write_i64(&mut bytes, GROUP_END_TS, end_ts);
        write_i64(&mut bytes, GROUP_RELEASE_PERIOD, release_period_seconds);
        write_u64(&mut bytes, GROUP_CLIFF_AMOUNT, cliff_amount);
        write_u64(&mut bytes, GROUP_AMOUNT_PER_PERIOD, amount_per_period);
        write_u16(&mut bytes, GROUP_SPLIT_COUNT, split_vault_count);
        write_u8(&mut bytes, GROUP_STATUS, LockStatus::Active as u8);
        write_u16(&mut bytes, GROUP_FLAGS, flags);
        write_address(&mut bytes, GROUP_ORACLE, &Address::default());
        write_address(&mut bytes, GROUP_DISTRIBUTOR, &Address::default());
        write_address(&mut bytes, GROUP_KEEPER, &Address::default());
        write_i64(&mut bytes, GROUP_CREATED_AT, now);
        write_u8(&mut bytes, GROUP_BUMP, bump);
    }
    Ok(())
}

fn process_deposit_vault(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 10, LockerError::InvalidAmount);
    let vault_index = read_u16(data, 0)?;
    let amount = read_u64(data, 2)?;
    require!(amount > 0, LockerError::InvalidAmount);
    let [creator, group, mint, source_token_account, vault, vault_token_account, token_program, system_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(group)?;
    require_writable(source_token_account)?;
    require_writable(vault)?;
    require_writable(vault_token_account)?;
    require_system_program(system_program)?;

    let group_state = read_group(group, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.mint == *mint.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.token_program == *token_program.address(),
        LockerError::InvalidTokenProgram
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        vault_index < group_state.split_vault_count,
        LockerError::InvalidSplitCount
    );
    let kind = require_token_program_for_mint(token_program, mint)?;
    let decimals = mint_decimals(kind, mint)?;
    validate_token_account(
        kind,
        source_token_account,
        mint.address(),
        creator.address(),
    )?;

    let index_bytes = vault_index.to_le_bytes();
    let (expected_vault, vault_bump) = Address::find_program_address(
        &[VAULT_SEED, group.address().as_ref(), &index_bytes],
        program_id,
    );
    require!(
        vault.address() == &expected_vault,
        LockerError::Unauthorized
    );
    let vault_bump_bytes = [vault_bump];
    let vault_seeds = [
        Seed::from(VAULT_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(&index_bytes),
        Seed::from(&vault_bump_bytes),
    ];
    let vault_signer = Signer::from(&vault_seeds);
    create_program_pda(vault, VAULT_LEN, program_id, creator, &[vault_signer])?;

    let (expected_vault_token, vault_token_bump) = Address::find_program_address(
        &[VAULT_TOKEN_SEED, group.address().as_ref(), &index_bytes],
        program_id,
    );
    require!(
        vault_token_account.address() == &expected_vault_token,
        LockerError::Unauthorized
    );
    let vault_token_bump_bytes = [vault_token_bump];
    let vault_token_seeds = [
        Seed::from(VAULT_TOKEN_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(&index_bytes),
        Seed::from(&vault_token_bump_bytes),
    ];
    let vault_token_signer = Signer::from(&vault_token_seeds);
    create_token_pda(
        kind,
        vault_token_account,
        token_program.address(),
        creator,
        &[vault_token_signer],
    )?;
    initialize_token_account(
        kind,
        vault_token_account,
        mint,
        vault.address(),
        token_program.address(),
    )?;

    {
        let mut bytes = init_account(vault, AccountKind::Vault, VAULT_LEN)?;
        write_address(&mut bytes, VAULT_GROUP, group.address());
        write_address(
            &mut bytes,
            VAULT_TOKEN_ACCOUNT,
            vault_token_account.address(),
        );
        write_address(&mut bytes, VAULT_RECIPIENT, &group_state.recipient);
        write_u64(&mut bytes, VAULT_DEPOSITED, amount);
        write_u64(&mut bytes, VAULT_WITHDRAWN, 0);
        write_u16(&mut bytes, VAULT_INDEX, vault_index);
        write_u8(&mut bytes, VAULT_STATUS, VaultStatus::Active as u8);
        write_u8(&mut bytes, VAULT_BUMP, vault_bump);
    }

    transfer_from_user(
        kind,
        source_token_account,
        vault_token_account,
        creator,
        mint,
        amount,
        decimals,
    )?;
    add_group_deposited(group, program_id, amount)
}

fn process_top_up_vault(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 8, LockerError::InvalidAmount);
    let amount = read_u64(data, 0)?;
    require!(amount > 0, LockerError::InvalidAmount);
    let [creator, group, mint, vault, source_token_account, vault_token_account, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(group)?;
    require_writable(vault)?;
    require_writable(source_token_account)?;
    require_writable(vault_token_account)?;

    let group_state = read_group(group, program_id)?;
    let vault_state = read_vault(vault, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.mint == *mint.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.token_account == *vault_token_account.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        vault_state.status == VaultStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        group_state.token_program == *token_program.address(),
        LockerError::InvalidTokenProgram
    );
    let kind = require_token_program_for_mint(token_program, mint)?;
    let decimals = mint_decimals(kind, mint)?;
    validate_token_account(
        kind,
        source_token_account,
        mint.address(),
        creator.address(),
    )?;
    validate_token_account(kind, vault_token_account, mint.address(), vault.address())?;

    transfer_from_user(
        kind,
        source_token_account,
        vault_token_account,
        creator,
        mint,
        amount,
        decimals,
    )?;
    add_vault_deposited(vault, program_id, amount)?;
    add_group_deposited(group, program_id, amount)
}

fn process_unlock_vault(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 8, LockerError::InvalidAmount);
    let requested_amount = read_u64(data, 0)?;
    let [recipient, group, mint, vault, vault_token_account, recipient_token_account, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let group_state = read_group(group, program_id)?;
    require!(
        group_state.mode != LockMode::PriceOracle && group_state.mode != LockMode::Milestone,
        LockerError::OracleConditionNotMet
    );
    let now = Clock::get()?.unix_timestamp;
    let unlocked_total = unlocked_amount(&group_state, now)?;
    let available_unlocked = unlocked_total.saturating_sub(group_state.total_withdrawn);
    withdraw_from_vault(
        program_id,
        recipient,
        group,
        &group_state,
        mint,
        vault,
        vault_token_account,
        recipient_token_account,
        token_program,
        requested_amount,
        available_unlocked,
    )
}

fn process_transfer_recipient(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 32, LockerError::InvalidRecipient);
    let [current_recipient, group, vault] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer(current_recipient)?;
    require_writable(vault)?;
    let group_state = read_group(group, program_id)?;
    let vault_state = read_vault(vault, program_id)?;
    let new_recipient = read_address(data, 0)?;
    require!(
        new_recipient != Address::default(),
        LockerError::InvalidRecipient
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.recipient == *current_recipient.address(),
        LockerError::Unauthorized
    );
    {
        let mut bytes = writable_state(vault, AccountKind::Vault, VAULT_LEN, program_id)?;
        write_address(&mut bytes, VAULT_RECIPIENT, &new_recipient);
    }
    Ok(())
}

fn process_create_schedule_entry(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 18, LockerError::InvalidSchedule);
    let index = read_u16(data, 0)?;
    let unlock_ts = read_i64(data, 2)?;
    let amount = read_u64(data, 10)?;
    require!(amount > 0, LockerError::InvalidAmount);
    let [creator, group, schedule, system_program] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(schedule)?;
    require_system_program(system_program)?;
    let group_state = read_group(group, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.mode == LockMode::Arbitrary,
        LockerError::InvalidLockMode
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    let now = Clock::get()?.unix_timestamp;
    require!(
        unlock_ts > now && unlock_ts >= group_state.start_ts && unlock_ts <= group_state.end_ts,
        LockerError::InvalidSchedule
    );

    let index_bytes = index.to_le_bytes();
    let (expected, bump) = Address::find_program_address(
        &[SCHEDULE_SEED, group.address().as_ref(), &index_bytes],
        program_id,
    );
    require!(schedule.address() == &expected, LockerError::Unauthorized);
    let bump_bytes = [bump];
    let seeds = [
        Seed::from(SCHEDULE_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(&index_bytes),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    create_program_pda(schedule, SCHEDULE_LEN, program_id, creator, &[signer])?;
    {
        let mut bytes = init_account(schedule, AccountKind::Schedule, SCHEDULE_LEN)?;
        write_address(&mut bytes, SCHEDULE_GROUP, group.address());
        write_u16(&mut bytes, SCHEDULE_INDEX, index);
        write_i64(&mut bytes, SCHEDULE_UNLOCK_TS, unlock_ts);
        write_u64(&mut bytes, SCHEDULE_AMOUNT, amount);
        write_u64(&mut bytes, SCHEDULE_CLAIMED, 0);
        write_u8(&mut bytes, SCHEDULE_BUMP, bump);
    }
    Ok(())
}

fn process_claim_schedule_entry(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 8, LockerError::InvalidAmount);
    let requested_amount = read_u64(data, 0)?;
    let [recipient, group, mint, vault, schedule, vault_token_account, recipient_token_account, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let group_state = read_group(group, program_id)?;
    let vault_state = read_vault(vault, program_id)?;
    let schedule_state = read_schedule(schedule, program_id)?;
    require!(
        group_state.mode == LockMode::Arbitrary,
        LockerError::InvalidLockMode
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    require!(
        schedule_state.group == *group.address(),
        LockerError::InvalidSchedule
    );
    require!(
        vault_state.recipient == *recipient.address(),
        LockerError::Unauthorized
    );
    require!(
        Clock::get()?.unix_timestamp >= schedule_state.unlock_ts,
        LockerError::UnlockNotAvailable
    );
    let remaining_schedule = schedule_state.amount.saturating_sub(schedule_state.claimed);
    let claim_amount = if requested_amount == 0 {
        remaining_schedule
    } else {
        requested_amount
    };
    require!(
        claim_amount > 0 && claim_amount <= remaining_schedule,
        LockerError::InvalidAmount
    );
    require!(
        claim_amount <= vault_state.deposited.saturating_sub(vault_state.withdrawn),
        LockerError::InvalidAmount
    );

    transfer_from_vault_signed(
        program_id,
        recipient,
        group,
        &group_state,
        mint,
        vault,
        &vault_state,
        vault_token_account,
        recipient_token_account,
        token_program,
        claim_amount,
    )?;
    add_schedule_claimed(schedule, program_id, claim_amount)?;
    finish_withdraw(group, vault, program_id, claim_amount)
}

fn process_create_oracle_condition(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 48, LockerError::InvalidOracle);
    let min_price_e9 = read_u64(data, 0)?;
    let max_price_e9 = read_u64(data, 8)?;
    let milestone_hash = read_bytes_32(data, 16)?;
    require!(
        min_price_e9 > 0 || max_price_e9 > 0 || milestone_hash != [0; 32],
        LockerError::InvalidOracle
    );
    let [creator, oracle_authority, group, oracle, system_program] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_signer(oracle_authority)?;
    require_writable(group)?;
    require_writable(oracle)?;
    require_system_program(system_program)?;
    let group_state = read_group(group, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        group_state.mode == LockMode::PriceOracle || group_state.mode == LockMode::Milestone,
        LockerError::InvalidLockMode
    );
    require!(
        group_state.oracle_condition == Address::default(),
        LockerError::InvalidOracle
    );

    let (expected, bump) =
        Address::find_program_address(&[ORACLE_SEED, group.address().as_ref()], program_id);
    require!(oracle.address() == &expected, LockerError::InvalidOracle);
    let bump_bytes = [bump];
    let seeds = [
        Seed::from(ORACLE_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    create_program_pda(oracle, ORACLE_LEN, program_id, creator, &[signer])?;
    {
        let mut bytes = init_account(oracle, AccountKind::Oracle, ORACLE_LEN)?;
        write_address(&mut bytes, ORACLE_GROUP, group.address());
        write_address(&mut bytes, ORACLE_AUTHORITY, oracle_authority.address());
        write_u64(&mut bytes, ORACLE_MIN_PRICE, min_price_e9);
        write_u64(&mut bytes, ORACLE_MAX_PRICE, max_price_e9);
        write_u64(&mut bytes, ORACLE_LAST_PRICE, 0);
        write_i64(&mut bytes, ORACLE_LAST_UPDATED, 0);
        write_u16(&mut bytes, ORACLE_SOURCE_MASK, 0);
        bytes[ORACLE_MILESTONE_HASH..ORACLE_MILESTONE_HASH + 32].copy_from_slice(&milestone_hash);
        write_u8(&mut bytes, ORACLE_SATISFIED, 0);
        write_u8(&mut bytes, ORACLE_BUMP, bump);
    }
    {
        let mut group_bytes = writable_state(group, AccountKind::Group, GROUP_LEN, program_id)?;
        write_address(&mut group_bytes, GROUP_ORACLE, oracle.address());
    }
    Ok(())
}

fn process_update_oracle_snapshot(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 42, LockerError::InvalidOracle);
    let price_e9 = read_u64(data, 0)?;
    let source_mask = read_u16(data, 8)?;
    let milestone_hash = read_bytes_32(data, 10)?;
    require!(
        price_e9 > 0 || milestone_hash != [0; 32],
        LockerError::InvalidOracle
    );
    let [oracle_authority, oracle] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer(oracle_authority)?;
    require_writable(oracle)?;
    let oracle_state = read_oracle(oracle, program_id)?;
    require!(
        oracle_state.authority == *oracle_authority.address(),
        LockerError::Unauthorized
    );
    let satisfied = (oracle_state.min_price_e9 > 0 && price_e9 >= oracle_state.min_price_e9)
        || (oracle_state.max_price_e9 > 0 && price_e9 > 0 && price_e9 <= oracle_state.max_price_e9)
        || (oracle_state.milestone_hash != [0; 32]
            && oracle_state.milestone_hash == milestone_hash);
    {
        let mut bytes = writable_state(oracle, AccountKind::Oracle, ORACLE_LEN, program_id)?;
        write_u64(&mut bytes, ORACLE_LAST_PRICE, price_e9);
        write_i64(
            &mut bytes,
            ORACLE_LAST_UPDATED,
            Clock::get()?.unix_timestamp,
        );
        write_u16(&mut bytes, ORACLE_SOURCE_MASK, source_mask);
        if satisfied {
            write_u8(&mut bytes, ORACLE_SATISFIED, 1);
        }
    }
    Ok(())
}

fn process_unlock_oracle_vault(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 8, LockerError::InvalidAmount);
    let requested_amount = read_u64(data, 0)?;
    let [recipient, group, mint, oracle, vault, vault_token_account, recipient_token_account, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let group_state = read_group(group, program_id)?;
    let oracle_state = read_oracle(oracle, program_id)?;
    require!(
        oracle_state.group == *group.address(),
        LockerError::InvalidOracle
    );
    require!(
        group_state.oracle_condition == *oracle.address() && oracle_state.satisfied,
        LockerError::OracleConditionNotMet
    );
    let vault_state = read_vault(vault, program_id)?;
    let available = vault_state.deposited.saturating_sub(vault_state.withdrawn);
    withdraw_from_vault(
        program_id,
        recipient,
        group,
        &group_state,
        mint,
        vault,
        vault_token_account,
        recipient_token_account,
        token_program,
        requested_amount,
        available,
    )
}

fn process_create_keeper_reserve(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 8, LockerError::InvalidAmount);
    let min_balance = read_u64(data, 0)?;
    let [creator, group, keeper, system_program] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(group)?;
    require_writable(keeper)?;
    require_system_program(system_program)?;
    let group_state = read_group(group, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    let (expected, bump) =
        Address::find_program_address(&[KEEPER_SEED, group.address().as_ref()], program_id);
    require!(keeper.address() == &expected, LockerError::Unauthorized);
    let bump_bytes = [bump];
    let seeds = [
        Seed::from(KEEPER_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    create_program_pda(keeper, KEEPER_LEN, program_id, creator, &[signer])?;
    {
        let mut bytes = init_account(keeper, AccountKind::Keeper, KEEPER_LEN)?;
        write_address(&mut bytes, KEEPER_GROUP, group.address());
        write_address(&mut bytes, KEEPER_AUTHORITY, creator.address());
        write_u64(&mut bytes, KEEPER_TOTAL_FUNDED, 0);
        write_u64(&mut bytes, KEEPER_TOTAL_SPENT, 0);
        write_u64(&mut bytes, KEEPER_MIN_BALANCE, min_balance);
        write_u8(&mut bytes, KEEPER_PAUSED, 0);
        write_u8(&mut bytes, KEEPER_BUMP, bump);
    }
    {
        let mut group_bytes = writable_state(group, AccountKind::Group, GROUP_LEN, program_id)?;
        write_address(&mut group_bytes, GROUP_KEEPER, keeper.address());
    }
    Ok(())
}

fn process_mark_keeper_spend(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 8, LockerError::InvalidAmount);
    let lamports_spent = read_u64(data, 0)?;
    let [keeper_authority, keeper] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer(keeper_authority)?;
    require_writable(keeper)?;
    let keeper_state = read_keeper(keeper, program_id)?;
    require!(
        keeper_state.authority == *keeper_authority.address(),
        LockerError::Unauthorized
    );
    let spent = keeper_state
        .total_spent
        .checked_add(lamports_spent)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    let rent_exempt = Rent::get()?.try_minimum_balance(KEEPER_LEN)?;
    let available_lamports = keeper.lamports().saturating_sub(rent_exempt);
    {
        let mut bytes = writable_state(keeper, AccountKind::Keeper, KEEPER_LEN, program_id)?;
        write_u64(&mut bytes, KEEPER_TOTAL_SPENT, spent);
        if available_lamports < keeper_state.min_balance_lamports {
            write_u8(&mut bytes, KEEPER_PAUSED, 1);
        }
    }
    Ok(())
}

fn process_create_merkle_distributor(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() == 56, LockerError::InvalidAmount);
    let merkle_root = read_bytes_32(data, 0)?;
    let total_amount = read_u64(data, 32)?;
    let start_ts = read_i64(data, 40)?;
    let end_ts = read_i64(data, 48)?;
    require!(total_amount > 0, LockerError::InvalidAmount);
    let [creator, group, vault, distributor, system_program] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(group)?;
    require_writable(distributor)?;
    require_system_program(system_program)?;
    let group_state = read_group(group, program_id)?;
    let vault_state = read_vault(vault, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.mode == LockMode::MerkleDistributor,
        LockerError::InvalidLockMode
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    require!(
        total_amount <= vault_state.deposited.saturating_sub(vault_state.withdrawn),
        LockerError::InvalidAmount
    );

    let (expected, bump) = Address::find_program_address(
        &[
            DISTRIBUTOR_SEED,
            group.address().as_ref(),
            vault.address().as_ref(),
        ],
        program_id,
    );
    require!(
        distributor.address() == &expected,
        LockerError::Unauthorized
    );
    let bump_bytes = [bump];
    let seeds = [
        Seed::from(DISTRIBUTOR_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(vault.address().as_ref()),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    create_program_pda(distributor, DISTRIBUTOR_LEN, program_id, creator, &[signer])?;
    {
        let mut bytes = init_account(distributor, AccountKind::Distributor, DISTRIBUTOR_LEN)?;
        write_address(&mut bytes, DISTRIBUTOR_GROUP, group.address());
        write_address(&mut bytes, DISTRIBUTOR_VAULT, vault.address());
        bytes[DISTRIBUTOR_ROOT..DISTRIBUTOR_ROOT + 32].copy_from_slice(&merkle_root);
        write_u64(&mut bytes, DISTRIBUTOR_TOTAL, total_amount);
        write_u64(&mut bytes, DISTRIBUTOR_CLAIMED, 0);
        write_u64(&mut bytes, DISTRIBUTOR_CLAIM_COUNT, 0);
        write_i64(&mut bytes, DISTRIBUTOR_START_TS, start_ts);
        write_i64(&mut bytes, DISTRIBUTOR_END_TS, end_ts);
        write_u8(&mut bytes, DISTRIBUTOR_BUMP, bump);
    }
    {
        let mut group_bytes = writable_state(group, AccountKind::Group, GROUP_LEN, program_id)?;
        write_address(&mut group_bytes, GROUP_DISTRIBUTOR, distributor.address());
    }
    Ok(())
}

fn process_claim_merkle(
    program_id: &Address,
    accounts: &mut [AccountView],
    data: &[u8],
) -> ProgramResult {
    require!(data.len() >= 20, LockerError::InvalidMerkleProof);
    let index = read_u64(data, 0)?;
    let amount = read_u64(data, 8)?;
    let proof_len = read_u32(data, 16)? as usize;
    require!(amount > 0, LockerError::InvalidAmount);
    require!(proof_len <= 32, LockerError::InvalidMerkleProof);
    require!(
        data.len() == 20 + proof_len * 32,
        LockerError::InvalidMerkleProof
    );
    let [claimant, group, mint, vault, distributor, claim_record, vault_token_account, claimant_token_account, token_program, system_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(claimant)?;
    require_writable(group)?;
    require_writable(vault)?;
    require_writable(distributor)?;
    require_writable(claim_record)?;
    require_writable(vault_token_account)?;
    require_writable(claimant_token_account)?;
    require_system_program(system_program)?;

    let group_state = read_group(group, program_id)?;
    let vault_state = read_vault(vault, program_id)?;
    let distributor_state = read_distributor(distributor, program_id)?;
    require!(
        group_state.mode == LockMode::MerkleDistributor,
        LockerError::InvalidLockMode
    );
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        group_state.merkle_distributor == *distributor.address(),
        LockerError::Unauthorized
    );
    require!(
        distributor_state.group == *group.address(),
        LockerError::Unauthorized
    );
    require!(
        distributor_state.vault == *vault.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    let now = Clock::get()?.unix_timestamp;
    require!(
        now >= distributor_state.start_ts,
        LockerError::UnlockNotAvailable
    );
    if distributor_state.end_ts > 0 {
        require!(
            now <= distributor_state.end_ts,
            LockerError::DistributorExpired
        );
    }
    let leaf = hash_leaf(index, claimant.address(), amount);
    require!(
        verify_merkle_proof(leaf, data, proof_len, distributor_state.merkle_root)?,
        LockerError::InvalidMerkleProof
    );
    let claimed_total = distributor_state
        .claimed_amount
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    require!(
        claimed_total <= distributor_state.total_amount,
        LockerError::InvalidAmount
    );
    require!(
        amount <= vault_state.deposited.saturating_sub(vault_state.withdrawn),
        LockerError::InvalidAmount
    );

    let index_bytes = index.to_le_bytes();
    let (expected, bump) = Address::find_program_address(
        &[CLAIM_SEED, distributor.address().as_ref(), &index_bytes],
        program_id,
    );
    require!(
        claim_record.address() == &expected,
        LockerError::Unauthorized
    );
    let bump_bytes = [bump];
    let seeds = [
        Seed::from(CLAIM_SEED),
        Seed::from(distributor.address().as_ref()),
        Seed::from(&index_bytes),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    create_program_pda(claim_record, CLAIM_LEN, program_id, claimant, &[signer])?;
    {
        let mut bytes = init_account(claim_record, AccountKind::Claim, CLAIM_LEN)?;
        write_address(&mut bytes, CLAIM_DISTRIBUTOR, distributor.address());
        write_address(&mut bytes, CLAIM_CLAIMANT, claimant.address());
        write_u64(&mut bytes, CLAIM_AMOUNT, amount);
        write_i64(&mut bytes, CLAIM_CLAIMED_AT, now);
        write_u8(&mut bytes, CLAIM_BUMP, bump);
    }

    transfer_from_vault_signed(
        program_id,
        claimant,
        group,
        &group_state,
        mint,
        vault,
        &vault_state,
        vault_token_account,
        claimant_token_account,
        token_program,
        amount,
    )?;
    add_distributor_claim(distributor, program_id, amount)?;
    finish_withdraw(group, vault, program_id, amount)
}

fn process_cancel_group(program_id: &Address, accounts: &mut [AccountView]) -> ProgramResult {
    let [creator, group, mint, vault, vault_token_account, refund_token_account, token_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    require_signer_writable(creator)?;
    require_writable(group)?;
    require_writable(vault)?;
    require_writable(vault_token_account)?;
    require_writable(refund_token_account)?;
    let group_state = read_group(group, program_id)?;
    let vault_state = read_vault(vault, program_id)?;
    require!(
        group_state.creator == *creator.address(),
        LockerError::Unauthorized
    );
    require!(group_state.flags & 1 == 1, LockerError::NotCancelable);
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    let remaining = vault_state.deposited.saturating_sub(vault_state.withdrawn);
    if remaining > 0 {
        transfer_from_vault_signed(
            program_id,
            creator,
            group,
            &group_state,
            mint,
            vault,
            &vault_state,
            vault_token_account,
            refund_token_account,
            token_program,
            remaining,
        )?;
    }
    {
        let mut group_bytes = writable_state(group, AccountKind::Group, GROUP_LEN, program_id)?;
        write_u8(&mut group_bytes, GROUP_STATUS, LockStatus::Canceled as u8);
    }
    {
        let mut vault_bytes = writable_state(vault, AccountKind::Vault, VAULT_LEN, program_id)?;
        write_u64(&mut vault_bytes, VAULT_WITHDRAWN, vault_state.deposited);
        write_u8(&mut vault_bytes, VAULT_STATUS, VaultStatus::Canceled as u8);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn withdraw_from_vault(
    program_id: &Address,
    recipient: &mut AccountView,
    group: &mut AccountView,
    group_state: &GroupSnapshot,
    mint: &mut AccountView,
    vault: &mut AccountView,
    vault_token_account: &mut AccountView,
    recipient_token_account: &mut AccountView,
    token_program: &mut AccountView,
    requested_amount: u64,
    unlocked_available: u64,
) -> ProgramResult {
    require_signer_writable(recipient)?;
    require_writable(group)?;
    require_writable(vault)?;
    require_writable(vault_token_account)?;
    require_writable(recipient_token_account)?;
    let vault_state = read_vault(vault, program_id)?;
    require!(
        group_state.status == LockStatus::Active as u8,
        LockerError::LockNotActive
    );
    require!(
        group_state.mint == *mint.address(),
        LockerError::Unauthorized
    );
    require!(
        group_state.token_program == *token_program.address(),
        LockerError::InvalidTokenProgram
    );
    require!(
        vault_state.group == *group.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.recipient == *recipient.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.token_account == *vault_token_account.address(),
        LockerError::Unauthorized
    );
    let remaining = vault_state.deposited.saturating_sub(vault_state.withdrawn);
    let claim_amount = if requested_amount == 0 {
        unlocked_available.min(remaining)
    } else {
        requested_amount
    };
    require!(claim_amount > 0, LockerError::UnlockNotAvailable);
    require!(
        claim_amount <= unlocked_available,
        LockerError::UnlockNotAvailable
    );
    require!(claim_amount <= remaining, LockerError::InvalidAmount);
    transfer_from_vault_signed(
        program_id,
        recipient,
        group,
        group_state,
        mint,
        vault,
        &vault_state,
        vault_token_account,
        recipient_token_account,
        token_program,
        claim_amount,
    )?;
    finish_withdraw(group, vault, program_id, claim_amount)
}

#[allow(clippy::too_many_arguments)]
fn transfer_from_vault_signed(
    _program_id: &Address,
    _recipient: &mut AccountView,
    group: &AccountView,
    group_state: &GroupSnapshot,
    mint: &AccountView,
    vault: &AccountView,
    vault_state: &VaultSnapshot,
    vault_token_account: &AccountView,
    destination_token_account: &AccountView,
    token_program: &AccountView,
    amount: u64,
) -> ProgramResult {
    require!(
        group_state.token_program == *token_program.address(),
        LockerError::InvalidTokenProgram
    );
    require!(
        group_state.mint == *mint.address(),
        LockerError::Unauthorized
    );
    require!(
        vault_state.token_account == *vault_token_account.address(),
        LockerError::Unauthorized
    );
    let kind = require_token_program_for_mint(token_program, mint)?;
    let decimals = mint_decimals(kind, mint)?;
    validate_token_account(kind, vault_token_account, mint.address(), vault.address())?;
    validate_token_account(
        kind,
        destination_token_account,
        mint.address(),
        _recipient.address(),
    )?;
    let index_bytes = vault_state.index.to_le_bytes();
    let bump_bytes = [vault_state.bump];
    let seeds = [
        Seed::from(VAULT_SEED),
        Seed::from(group.address().as_ref()),
        Seed::from(&index_bytes),
        Seed::from(&bump_bytes),
    ];
    let signer = Signer::from(&seeds);
    match kind {
        TokenProgramKind::Spl => pinocchio_token::instructions::TransferChecked::new(
            vault_token_account,
            mint,
            destination_token_account,
            vault,
            amount,
            decimals,
        )
        .invoke_signed(&[signer]),
        TokenProgramKind::Token2022 => pinocchio_token_2022::instructions::TransferChecked {
            from: vault_token_account,
            mint,
            to: destination_token_account,
            authority: vault,
            amount,
            decimals,
            token_program: token_program.address(),
        }
        .invoke_signed(&[signer]),
    }
}

fn read_group(account: &AccountView, program_id: &Address) -> Result<GroupSnapshot, ProgramError> {
    let bytes = readable_state(account, AccountKind::Group, GROUP_LEN, program_id)?;
    Ok(GroupSnapshot {
        creator: read_address(&bytes, GROUP_CREATOR)?,
        mint: read_address(&bytes, GROUP_MINT)?,
        token_program: read_address(&bytes, GROUP_TOKEN_PROGRAM)?,
        mode: LockMode::try_from(read_u8(&bytes, GROUP_MODE)?)?,
        recipient: read_address(&bytes, GROUP_RECIPIENT)?,
        total_deposited: read_u64(&bytes, GROUP_TOTAL_DEPOSITED)?,
        total_withdrawn: read_u64(&bytes, GROUP_TOTAL_WITHDRAWN)?,
        start_ts: read_i64(&bytes, GROUP_START_TS)?,
        cliff_ts: read_i64(&bytes, GROUP_CLIFF_TS)?,
        end_ts: read_i64(&bytes, GROUP_END_TS)?,
        release_period_seconds: read_i64(&bytes, GROUP_RELEASE_PERIOD)?,
        cliff_amount: read_u64(&bytes, GROUP_CLIFF_AMOUNT)?,
        amount_per_period: read_u64(&bytes, GROUP_AMOUNT_PER_PERIOD)?,
        split_vault_count: read_u16(&bytes, GROUP_SPLIT_COUNT)?,
        status: read_u8(&bytes, GROUP_STATUS)?,
        flags: read_u16(&bytes, GROUP_FLAGS)?,
        oracle_condition: read_address(&bytes, GROUP_ORACLE)?,
        merkle_distributor: read_address(&bytes, GROUP_DISTRIBUTOR)?,
        keeper_reserve: read_address(&bytes, GROUP_KEEPER)?,
    })
}

fn read_vault(account: &AccountView, program_id: &Address) -> Result<VaultSnapshot, ProgramError> {
    let bytes = readable_state(account, AccountKind::Vault, VAULT_LEN, program_id)?;
    Ok(VaultSnapshot {
        group: read_address(&bytes, VAULT_GROUP)?,
        token_account: read_address(&bytes, VAULT_TOKEN_ACCOUNT)?,
        recipient: read_address(&bytes, VAULT_RECIPIENT)?,
        deposited: read_u64(&bytes, VAULT_DEPOSITED)?,
        withdrawn: read_u64(&bytes, VAULT_WITHDRAWN)?,
        index: read_u16(&bytes, VAULT_INDEX)?,
        status: read_u8(&bytes, VAULT_STATUS)?,
        bump: read_u8(&bytes, VAULT_BUMP)?,
    })
}

fn read_schedule(
    account: &AccountView,
    program_id: &Address,
) -> Result<ScheduleSnapshot, ProgramError> {
    let bytes = readable_state(account, AccountKind::Schedule, SCHEDULE_LEN, program_id)?;
    Ok(ScheduleSnapshot {
        group: read_address(&bytes, SCHEDULE_GROUP)?,
        unlock_ts: read_i64(&bytes, SCHEDULE_UNLOCK_TS)?,
        amount: read_u64(&bytes, SCHEDULE_AMOUNT)?,
        claimed: read_u64(&bytes, SCHEDULE_CLAIMED)?,
    })
}

fn read_oracle(
    account: &AccountView,
    program_id: &Address,
) -> Result<OracleSnapshot, ProgramError> {
    let bytes = readable_state(account, AccountKind::Oracle, ORACLE_LEN, program_id)?;
    Ok(OracleSnapshot {
        group: read_address(&bytes, ORACLE_GROUP)?,
        authority: read_address(&bytes, ORACLE_AUTHORITY)?,
        min_price_e9: read_u64(&bytes, ORACLE_MIN_PRICE)?,
        max_price_e9: read_u64(&bytes, ORACLE_MAX_PRICE)?,
        milestone_hash: read_bytes_32(&bytes, ORACLE_MILESTONE_HASH)?,
        satisfied: read_u8(&bytes, ORACLE_SATISFIED)? != 0,
    })
}

fn read_distributor(
    account: &AccountView,
    program_id: &Address,
) -> Result<DistributorSnapshot, ProgramError> {
    let bytes = readable_state(
        account,
        AccountKind::Distributor,
        DISTRIBUTOR_LEN,
        program_id,
    )?;
    Ok(DistributorSnapshot {
        group: read_address(&bytes, DISTRIBUTOR_GROUP)?,
        vault: read_address(&bytes, DISTRIBUTOR_VAULT)?,
        merkle_root: read_bytes_32(&bytes, DISTRIBUTOR_ROOT)?,
        total_amount: read_u64(&bytes, DISTRIBUTOR_TOTAL)?,
        claimed_amount: read_u64(&bytes, DISTRIBUTOR_CLAIMED)?,
        start_ts: read_i64(&bytes, DISTRIBUTOR_START_TS)?,
        end_ts: read_i64(&bytes, DISTRIBUTOR_END_TS)?,
    })
}

fn read_keeper(
    account: &AccountView,
    program_id: &Address,
) -> Result<KeeperSnapshot, ProgramError> {
    let bytes = readable_state(account, AccountKind::Keeper, KEEPER_LEN, program_id)?;
    Ok(KeeperSnapshot {
        authority: read_address(&bytes, KEEPER_AUTHORITY)?,
        min_balance_lamports: read_u64(&bytes, KEEPER_MIN_BALANCE)?,
        total_spent: read_u64(&bytes, KEEPER_TOTAL_SPENT)?,
    })
}

fn unlocked_amount(group: &GroupSnapshot, now: i64) -> Result<u64, ProgramError> {
    if group.status != LockStatus::Active as u8 {
        return Ok(0);
    }
    match group.mode {
        LockMode::UnlockDate => {
            if now >= group.end_ts {
                Ok(group.total_deposited)
            } else {
                Ok(0)
            }
        }
        LockMode::Linear => {
            if now < group.cliff_ts {
                return Ok(0);
            }
            if now >= group.end_ts {
                return Ok(group.total_deposited);
            }
            let mut unlocked = group.cliff_amount;
            if group.release_period_seconds > 0 && group.amount_per_period > 0 {
                let elapsed = now.saturating_sub(group.start_ts).max(0) as u64;
                let periods = elapsed / group.release_period_seconds as u64;
                unlocked = unlocked
                    .checked_add(
                        periods
                            .checked_mul(group.amount_per_period)
                            .ok_or(locker_error(LockerError::MathOverflow))?,
                    )
                    .ok_or(locker_error(LockerError::MathOverflow))?;
            }
            Ok(unlocked.min(group.total_deposited))
        }
        LockMode::Arbitrary
        | LockMode::PriceOracle
        | LockMode::Milestone
        | LockMode::MerkleDistributor => Ok(0),
    }
}

fn add_group_deposited(
    group: &mut AccountView,
    program_id: &Address,
    amount: u64,
) -> ProgramResult {
    let current = read_group(group, program_id)?.total_deposited;
    let updated = current
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    let mut bytes = writable_state(group, AccountKind::Group, GROUP_LEN, program_id)?;
    write_u64(&mut bytes, GROUP_TOTAL_DEPOSITED, updated);
    Ok(())
}

fn add_vault_deposited(
    vault: &mut AccountView,
    program_id: &Address,
    amount: u64,
) -> ProgramResult {
    let current = read_vault(vault, program_id)?.deposited;
    let updated = current
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    let mut bytes = writable_state(vault, AccountKind::Vault, VAULT_LEN, program_id)?;
    write_u64(&mut bytes, VAULT_DEPOSITED, updated);
    Ok(())
}

fn add_schedule_claimed(
    schedule: &mut AccountView,
    program_id: &Address,
    amount: u64,
) -> ProgramResult {
    let current = read_schedule(schedule, program_id)?.claimed;
    let updated = current
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    let mut bytes = writable_state(schedule, AccountKind::Schedule, SCHEDULE_LEN, program_id)?;
    write_u64(&mut bytes, SCHEDULE_CLAIMED, updated);
    Ok(())
}

fn add_distributor_claim(
    distributor: &mut AccountView,
    program_id: &Address,
    amount: u64,
) -> ProgramResult {
    let state = read_distributor(distributor, program_id)?;
    let claimed = state
        .claimed_amount
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    let count = read_u64(
        &readable_state(
            distributor,
            AccountKind::Distributor,
            DISTRIBUTOR_LEN,
            program_id,
        )?,
        DISTRIBUTOR_CLAIM_COUNT,
    )?
    .checked_add(1)
    .ok_or(locker_error(LockerError::MathOverflow))?;
    let mut bytes = writable_state(
        distributor,
        AccountKind::Distributor,
        DISTRIBUTOR_LEN,
        program_id,
    )?;
    write_u64(&mut bytes, DISTRIBUTOR_CLAIMED, claimed);
    write_u64(&mut bytes, DISTRIBUTOR_CLAIM_COUNT, count);
    Ok(())
}

fn finish_withdraw(
    group: &mut AccountView,
    vault: &mut AccountView,
    program_id: &Address,
    amount: u64,
) -> ProgramResult {
    let vault_state = read_vault(vault, program_id)?;
    let vault_withdrawn = vault_state
        .withdrawn
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    {
        let mut vault_bytes = writable_state(vault, AccountKind::Vault, VAULT_LEN, program_id)?;
        write_u64(&mut vault_bytes, VAULT_WITHDRAWN, vault_withdrawn);
        if vault_withdrawn >= vault_state.deposited {
            write_u8(&mut vault_bytes, VAULT_STATUS, VaultStatus::Drained as u8);
        }
    }

    let group_state = read_group(group, program_id)?;
    let group_withdrawn = group_state
        .total_withdrawn
        .checked_add(amount)
        .ok_or(locker_error(LockerError::MathOverflow))?;
    {
        let mut group_bytes = writable_state(group, AccountKind::Group, GROUP_LEN, program_id)?;
        write_u64(&mut group_bytes, GROUP_TOTAL_WITHDRAWN, group_withdrawn);
        if group_withdrawn >= group_state.total_deposited {
            write_u8(&mut group_bytes, GROUP_STATUS, LockStatus::Completed as u8);
        }
    }
    Ok(())
}

fn readable_state<'a>(
    account: &'a AccountView,
    kind: AccountKind,
    len: usize,
    program_id: &Address,
) -> Result<pinocchio::account::Ref<'a, [u8]>, ProgramError> {
    if !account.owned_by(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }
    if account.data_len() != len {
        return Err(ProgramError::InvalidAccountData);
    }
    let bytes = account.try_borrow()?;
    assert_header(&bytes, kind)?;
    Ok(bytes)
}

fn writable_state<'a>(
    account: &'a mut AccountView,
    kind: AccountKind,
    len: usize,
    program_id: &Address,
) -> Result<RefMut<'a, [u8]>, ProgramError> {
    if !account.owned_by(program_id) {
        return Err(ProgramError::InvalidAccountOwner);
    }
    if account.data_len() != len {
        return Err(ProgramError::InvalidAccountData);
    }
    let bytes = account.try_borrow_mut()?;
    assert_header(&bytes, kind)?;
    Ok(bytes)
}

fn init_account<'a>(
    account: &'a mut AccountView,
    kind: AccountKind,
    len: usize,
) -> Result<RefMut<'a, [u8]>, ProgramError> {
    if account.data_len() != len {
        return Err(ProgramError::InvalidAccountData);
    }
    let mut bytes = account.try_borrow_mut()?;
    bytes[..HEADER_MAGIC.len()].copy_from_slice(HEADER_MAGIC);
    bytes[HEADER_KIND_OFFSET] = kind as u8;
    bytes[HEADER_VERSION_OFFSET] = STATE_VERSION;
    Ok(bytes)
}

fn assert_header(bytes: &[u8], kind: AccountKind) -> ProgramResult {
    if bytes.len() < HEADER_LEN
        || &bytes[..HEADER_MAGIC.len()] != HEADER_MAGIC
        || bytes[HEADER_KIND_OFFSET] != kind as u8
        || bytes[HEADER_VERSION_OFFSET] != STATE_VERSION
    {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn create_program_pda(
    account: &mut AccountView,
    space: usize,
    program_id: &Address,
    payer: &AccountView,
    signers: &[Signer],
) -> ProgramResult {
    if !account.is_data_empty() || account.owner() != &pinocchio_system::ID {
        return Err(ProgramError::AccountAlreadyInitialized);
    }
    pinocchio_system::create_account_with_minimum_balance_signed(
        account, space, program_id, payer, None, signers,
    )
}

fn create_token_pda(
    kind: TokenProgramKind,
    account: &mut AccountView,
    token_program: &Address,
    payer: &AccountView,
    signers: &[Signer],
) -> ProgramResult {
    if !account.is_data_empty() || account.owner() != &pinocchio_system::ID {
        return Err(ProgramError::AccountAlreadyInitialized);
    }
    let space = match kind {
        TokenProgramKind::Spl => pinocchio_token::state::Account::LEN,
        TokenProgramKind::Token2022 => pinocchio_token_2022::state::Account::BASE_LEN,
    };
    pinocchio_system::create_account_with_minimum_balance_signed(
        account,
        space,
        token_program,
        payer,
        None,
        signers,
    )
}

fn require_token_program_for_mint(
    token_program: &AccountView,
    mint: &AccountView,
) -> Result<TokenProgramKind, ProgramError> {
    let kind = if token_program.address() == &pinocchio_token::ID {
        TokenProgramKind::Spl
    } else if token_program.address() == &pinocchio_token_2022::ID {
        TokenProgramKind::Token2022
    } else {
        return Err(locker_error(LockerError::InvalidTokenProgram));
    };
    require!(token_program.executable(), LockerError::InvalidTokenProgram);
    require!(
        mint.owner() == token_program.address(),
        LockerError::InvalidTokenProgram
    );
    Ok(kind)
}

fn mint_decimals(kind: TokenProgramKind, mint: &AccountView) -> Result<u8, ProgramError> {
    verify_safe_mint(kind, mint)?;
    match kind {
        TokenProgramKind::Spl => {
            let mint_state = pinocchio_token::state::Mint::from_account_view(mint)?;
            require!(
                mint_state.is_initialized(),
                LockerError::InvalidTokenProgram
            );
            Ok(mint_state.decimals())
        }
        TokenProgramKind::Token2022 => {
            let mint_state = pinocchio_token_2022::state::Mint::from_account_view(mint)?;
            require!(
                mint_state.is_initialized(),
                LockerError::InvalidTokenProgram
            );
            Ok(mint_state.decimals())
        }
    }
}

fn verify_safe_mint(kind: TokenProgramKind, mint: &AccountView) -> ProgramResult {
    if let TokenProgramKind::Token2022 = kind {
        require!(
            mint.data_len() == pinocchio_token_2022::state::Mint::BASE_LEN,
            LockerError::Token2022ExtensionUnsupported
        );
    }
    Ok(())
}

fn verify_safe_token_account(kind: TokenProgramKind, account: &AccountView) -> ProgramResult {
    if let TokenProgramKind::Token2022 = kind {
        let base_len = pinocchio_token_2022::state::Account::BASE_LEN;
        if account.data_len() == base_len {
            return Ok(());
        }
        let extension_start = base_len
            .checked_add(1)
            .ok_or(locker_error(LockerError::MathOverflow))?;
        let expected_len = extension_start
            .checked_add(TOKEN_2022_EXTENSION_HEADER_LEN)
            .ok_or(locker_error(LockerError::MathOverflow))?;
        require!(
            account.data_len() == expected_len,
            LockerError::Token2022ExtensionUnsupported
        );
        let bytes = account.try_borrow()?;
        let extension_len_offset = extension_start
            .checked_add(2)
            .ok_or(locker_error(LockerError::MathOverflow))?;
        let extension_type_bytes = bytes
            .get(extension_start..extension_len_offset)
            .ok_or(ProgramError::InvalidAccountData)?;
        let extension_len_end = extension_len_offset
            .checked_add(2)
            .ok_or(locker_error(LockerError::MathOverflow))?;
        let extension_len_bytes = bytes
            .get(extension_len_offset..extension_len_end)
            .ok_or(ProgramError::InvalidAccountData)?;
        let extension_type = u16::from_le_bytes([extension_type_bytes[0], extension_type_bytes[1]]);
        let extension_len = u16::from_le_bytes([extension_len_bytes[0], extension_len_bytes[1]]);
        require!(
            bytes[base_len] == TOKEN_2022_ACCOUNT_TYPE_ACCOUNT
                && extension_type == TOKEN_2022_IMMUTABLE_OWNER_EXTENSION
                && extension_len == 0,
            LockerError::Token2022ExtensionUnsupported
        );
    }
    Ok(())
}

fn validate_token_account(
    kind: TokenProgramKind,
    account: &AccountView,
    mint: &Address,
    owner: &Address,
) -> ProgramResult {
    verify_safe_token_account(kind, account)?;
    match kind {
        TokenProgramKind::Spl => {
            let state = pinocchio_token::state::Account::from_account_view(account)?;
            require!(state.mint() == mint, LockerError::InvalidTokenProgram);
            require!(state.owner() == owner, LockerError::Unauthorized);
            require!(!state.is_frozen(), LockerError::InvalidTokenProgram);
        }
        TokenProgramKind::Token2022 => {
            let state = pinocchio_token_2022::state::Account::from_account_view(account)?;
            require!(state.mint() == mint, LockerError::InvalidTokenProgram);
            require!(state.owner() == owner, LockerError::Unauthorized);
            require!(!state.is_frozen(), LockerError::InvalidTokenProgram);
        }
    }
    Ok(())
}

fn initialize_token_account(
    kind: TokenProgramKind,
    account: &AccountView,
    mint: &AccountView,
    owner: &Address,
    token_program: &Address,
) -> ProgramResult {
    match kind {
        TokenProgramKind::Spl => {
            pinocchio_token::instructions::InitializeAccount3::new(account, mint, owner).invoke()
        }
        TokenProgramKind::Token2022 => pinocchio_token_2022::instructions::InitializeAccount3 {
            account,
            mint,
            owner,
            token_program,
        }
        .invoke(),
    }
}

fn transfer_from_user(
    kind: TokenProgramKind,
    from: &AccountView,
    to: &AccountView,
    authority: &AccountView,
    mint: &AccountView,
    amount: u64,
    decimals: u8,
) -> ProgramResult {
    match kind {
        TokenProgramKind::Spl => pinocchio_token::instructions::TransferChecked::new(
            from, mint, to, authority, amount, decimals,
        )
        .invoke(),
        TokenProgramKind::Token2022 => pinocchio_token_2022::instructions::TransferChecked {
            from,
            mint,
            to,
            authority,
            amount,
            decimals,
            token_program: &pinocchio_token_2022::ID,
        }
        .invoke(),
    }
}

fn require_signer(account: &AccountView) -> ProgramResult {
    if !account.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    Ok(())
}

fn require_writable(account: &AccountView) -> ProgramResult {
    if !account.is_writable() {
        return Err(ProgramError::InvalidArgument);
    }
    Ok(())
}

fn require_signer_writable(account: &AccountView) -> ProgramResult {
    require_signer(account)?;
    require_writable(account)
}

fn require_system_program(account: &AccountView) -> ProgramResult {
    if account.address() != &pinocchio_system::ID || !account.executable() {
        return Err(ProgramError::IncorrectProgramId);
    }
    Ok(())
}

fn hash_leaf(index: u64, claimant: &Address, amount: u64) -> [u8; 32] {
    let index_bytes = index.to_le_bytes();
    let amount_bytes = amount.to_le_bytes();
    solana_keccak_hasher::hashv(&[&index_bytes, claimant.as_ref(), &amount_bytes]).to_bytes()
}

fn hash_pair(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    match left.cmp(right) {
        Ordering::Greater => solana_keccak_hasher::hashv(&[right, left]).to_bytes(),
        _ => solana_keccak_hasher::hashv(&[left, right]).to_bytes(),
    }
}

fn verify_merkle_proof(
    mut computed: [u8; 32],
    data: &[u8],
    proof_len: usize,
    root: [u8; 32],
) -> Result<bool, ProgramError> {
    let mut offset = 20;
    for _ in 0..proof_len {
        let sibling = read_bytes_32(data, offset)?;
        computed = hash_pair(&computed, &sibling);
        offset += 32;
    }
    Ok(computed == root)
}

fn read_u8(data: &[u8], offset: usize) -> Result<u8, ProgramError> {
    data.get(offset)
        .copied()
        .ok_or(ProgramError::InvalidInstructionData)
}

fn read_u16(data: &[u8], offset: usize) -> Result<u16, ProgramError> {
    let bytes = data
        .get(offset..offset + 2)
        .ok_or(ProgramError::InvalidInstructionData)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32, ProgramError> {
    let bytes = data
        .get(offset..offset + 4)
        .ok_or(ProgramError::InvalidInstructionData)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u64(data: &[u8], offset: usize) -> Result<u64, ProgramError> {
    let bytes = data
        .get(offset..offset + 8)
        .ok_or(ProgramError::InvalidInstructionData)?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn read_i64(data: &[u8], offset: usize) -> Result<i64, ProgramError> {
    let bytes = data
        .get(offset..offset + 8)
        .ok_or(ProgramError::InvalidInstructionData)?;
    Ok(i64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn read_bytes_32(data: &[u8], offset: usize) -> Result<[u8; 32], ProgramError> {
    let bytes = data
        .get(offset..offset + 32)
        .ok_or(ProgramError::InvalidInstructionData)?;
    let mut out = [0u8; 32];
    out.copy_from_slice(bytes);
    Ok(out)
}

fn read_address(data: &[u8], offset: usize) -> Result<Address, ProgramError> {
    Ok(Address::from(read_bytes_32(data, offset)?))
}

fn write_u8(data: &mut [u8], offset: usize, value: u8) {
    data[offset] = value;
}

fn write_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn write_i64(data: &mut [u8], offset: usize, value: i64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn write_address(data: &mut [u8], offset: usize, value: &Address) {
    data[offset..offset + 32].copy_from_slice(value.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_lengths_are_fixed() {
        assert_eq!(GROUP_LEN, 311);
        assert_eq!(VAULT_LEN, 124);
        assert_eq!(SCHEDULE_LEN, 67);
        assert_eq!(ORACLE_LEN, 140);
        assert_eq!(DISTRIBUTOR_LEN, 145);
        assert_eq!(CLAIM_LEN, 89);
        assert_eq!(KEEPER_LEN, 98);
    }

    #[test]
    fn merkle_hash_matches_sorted_pairs() {
        let a = [1u8; 32];
        let b = [2u8; 32];
        assert_eq!(hash_pair(&a, &b), hash_pair(&b, &a));
    }
}
