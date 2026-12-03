use std::time::Duration;

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::Mailbox,
    transport::smtp::authentication::Credentials,
};

use crate::application::{access::AccessError, onboarding::InvitationMail};

pub struct SmtpInvitationMail {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    sender: Mailbox,
    continue_url: String,
}

impl SmtpInvitationMail {
    pub fn new(
        host: &str,
        port: u16,
        credentials: Option<(String, String)>,
        allow_local_plaintext: bool,
        sender: &str,
        continue_url: String,
    ) -> Result<Self, AccessError> {
        let smtp = if allow_local_plaintext {
            if !matches!(host, "127.0.0.1" | "localhost" | "::1") || credentials.is_some() {
                return Err(
                    "plaintext SMTP is available only for an unauthenticated loopback mail sink"
                        .into(),
                );
            }
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?
        };
        let smtp = smtp.port(port).timeout(Some(Duration::from_secs(15)));
        let transport = match credentials {
            Some((user, password)) => smtp.credentials(Credentials::new(user, password)).build(),
            None => smtp.build(),
        };
        Ok(Self {
            transport,
            sender: sender.parse()?,
            continue_url,
        })
    }

    pub async fn send_review_task(
        &self,
        email: &str,
        url: &str,
        assignment: uuid::Uuid,
    ) -> Result<(), AccessError> {
        let message_id = format!("<review-{assignment}@{}>", self.sender.email.domain());
        let message = Message::builder()
            .from(self.sender.clone())
            .to(email.parse()?)
            .message_id(Some(message_id))
            .subject("A review is ready for you")
            .body(format!("A review is now available in Employee Performance. Sign in to open My Reviews:\n\n{url}\n"))?;
        self.transport.send(message).await?;
        Ok(())
    }
}

impl InvitationMail for SmtpInvitationMail {
    async fn send_existing(&self, email: &str) -> Result<(), AccessError> {
        let message = Message::builder().from(self.sender.clone()).to(email.parse()?)
            .subject("Invitation to Employee Performance")
            .body(format!("You've been invited to join a company in Employee Performance.\n\nSign in and review your invitation:\n{}\n",self.continue_url))?;
        self.transport.send(message).await?;
        Ok(())
    }
}
