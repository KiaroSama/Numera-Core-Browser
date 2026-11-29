use crate::{
    error,
    journal::{self, Journal, OperationRecord, ProfileRecord, SessionRecord},
    journal_error, now,
};
use core_contracts::{CoreError, OperationView};
use core_domain::{ErrorCode, OperationId, OperationState, RequestId};
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct OperationService(pub(crate) Arc<Journal>);

impl OperationService {
    pub fn new(journal: Arc<Journal>) -> Self {
        Self(journal)
    }

    pub(crate) fn replay(
        &self,
        principal: &str,
        kind: &str,
        request: &RequestId,
    ) -> Result<Option<OperationRecord>, CoreError> {
        self.0.read(|db| replay(db, principal, kind, request))
    }

    pub(crate) fn submit(
        &self,
        profile: &ProfileRecord,
        session: &SessionRecord,
        op: &OperationRecord,
        request: &RequestId,
    ) -> Result<(OperationRecord, bool), CoreError> {
        self.0.write(|tx| {
            if let Some(saved) = replay(tx, &profile.owner, "session.launch", request)? {
                return Ok((saved, false));
            }
            journal::persist_launch(tx, profile, session, op, request)?;
            self.0.append_event(tx, session, Some(&op.id))?;
            Ok((op.clone(), true))
        })
    }

    pub(crate) fn submit_stop(
        &self,
        principal: &str,
        session: &SessionRecord,
        op: &OperationRecord,
        request: &RequestId,
    ) -> Result<(OperationRecord, bool), CoreError> {
        self.0.write(|tx| {
            if let Some(saved) = replay(tx, principal, "session.stop", request)? {
                return Ok((saved, false));
            }
            journal::persist_operation(tx, op, request, principal, "session.stop")?;
            self.0.append_event(tx, session, Some(&op.id))?;
            Ok((op.clone(), true))
        })
    }

    pub fn get(&self, principal: &str, id: &OperationId) -> Result<OperationView, CoreError> {
        self.0.read(|db| {
            journal::sql(db.query_row("SELECT state,error_json FROM operations WHERE operation_id=?1 AND principal=?2", params![id.as_str(), principal], |row| Ok(OperationView { operation_id: id.clone(), state: journal::decode_at(row,0)?, error: journal::optional_json_at(row,1)? })).optional())?
                .ok_or_else(|| error(ErrorCode::AuthorizationDenied,"The operation is unavailable to this principal."))
        })
    }

    pub fn cancel(&self, principal: &str, id: &OperationId) -> Result<OperationView, CoreError> {
        let mut view = self.get(principal, id)?;
        if matches!(
            view.state,
            OperationState::Accepted | OperationState::Running
        ) {
            view.state = self.transition(id, OperationState::CancelRequested, None)?;
        }
        Ok(view)
    }

    pub(crate) fn transition(
        &self,
        id: &OperationId,
        state: OperationState,
        failure: Option<&CoreError>,
    ) -> Result<OperationState, CoreError> {
        self.0.write(|tx| {
            let current = journal::sql(tx.query_row("SELECT state FROM operations WHERE operation_id=?1", [id.as_str()], |row| journal::decode_at(row,0)))?;
            let allowed = match current {
                OperationState::Accepted => matches!(state, OperationState::Running | OperationState::CancelRequested | OperationState::Failed | OperationState::OutcomeUnknown),
                OperationState::Running => !matches!(state, OperationState::Accepted),
                OperationState::CancelRequested => matches!(state, OperationState::Succeeded | OperationState::Cancelled | OperationState::Failed | OperationState::OutcomeUnknown),
                _ => false,
            };
            if allowed {
                journal::sql(tx.execute("UPDATE operations SET state=?2,error_json=?3,updated_at_utc=?4 WHERE operation_id=?1", params![id.as_str(),journal::tag(&state)?,failure.map(journal::encode).transpose()?,now()]))?;
                Ok(state)
            } else { Ok(current) }
        })
    }
}

fn replay(
    db: &Connection,
    principal: &str,
    kind: &str,
    request: &RequestId,
) -> Result<Option<OperationRecord>, CoreError> {
    let saved: Option<String> = journal::sql(db.query_row("SELECT response_json FROM idempotency_keys WHERE principal=?1 AND operation=?2 AND request_id=?3", params![principal,kind,request.as_str()], |row| row.get(0)).optional())?;
    saved
        .map(|value| serde_json::from_str(&value).map_err(|_| journal_error()))
        .transpose()
}
